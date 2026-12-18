//! The tree sink through which `html5ever` builds our tree
//! (`html_tree.rs`), charging the budget (`html_budget.rs`) as it goes.
//!
//! Every method is O(1), or charges its work: an element is charged when
//! it is made, with the bytes of its name and attributes, so the copies
//! that the tree builder makes of open formatting elements (`<b>`,
//! `<font>`, …) count in full; adding attributes to `<html>` or `<body>`
//! is charged for the attributes already there and the new ones; moving
//! children (the adoption agency's `reparent_children`) is charged per
//! child moved, after the move. Once the budget is spent, nothing more is
//! stored: new elements get ids outside the tree, and changes are
//! ignored; the driver stops feeding input at the next piece.

use std::borrow::Cow;
use std::cell::{Cell, RefCell, RefMut};
use std::rc::Rc;

use html5ever::tendril::StrTendril;
use html5ever::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{Attribute, QualName, local_name, ns};

use crate::html_budget::{Budget, HtmlRefused};
use crate::html_tree::{DOCUMENT, NodeId, Tree};

/// A node as the tree builder holds it: elements keep their name, which
/// it asks for often.
#[derive(Clone)]
pub(crate) struct Handle {
    id: NodeId,
    name: QualName,
}

/// Builds a [`Tree`] within a [`Budget`]; its output is the tree, unless
/// the budget ran out.
pub(crate) struct BudgetedSink {
    tree: RefCell<Tree>,
    budget: Rc<Budget>,
    /// How many ids were handed out outside the tree.
    outside: Cell<usize>,
}

impl BudgetedSink {
    /// A sink with an empty tree, charging `budget`.
    pub fn new(budget: Rc<Budget>) -> Self {
        Self {
            tree: RefCell::new(Tree::new()),
            budget,
            outside: Cell::new(0),
        }
    }

    /// A handle to nothing in the tree, distinct from every other: the
    /// tree builder tells nodes apart by `same_node`.
    fn outside(&self, name: QualName) -> Handle {
        self.outside.set(self.outside.get() + 1);
        Handle {
            id: usize::MAX - self.outside.get(),
            name,
        }
    }

    fn handle(id: NodeId) -> Handle {
        Handle {
            id,
            name: no_name(),
        }
    }

    /// The tree to change, unless the budget is spent.
    fn tree(&self) -> Option<RefMut<'_, Tree>> {
        (!self.budget.is_spent()).then(|| self.tree.borrow_mut())
    }
}

/// The name of nodes that are not elements; the tree builder never asks.
fn no_name() -> QualName {
    QualName::new(None, ns!(), local_name!(""))
}

/// The bytes the attributes take in the tree.
fn attribute_bytes(attrs: &[Attribute]) -> usize {
    attrs
        .iter()
        .map(|attr| attr.name.local.len() + attr.value.len())
        .sum()
}

impl TreeSink for BudgetedSink {
    type Handle = Handle;
    type Output = Result<Tree, HtmlRefused>;
    type ElemName<'a> = &'a QualName;

    fn finish(self) -> Self::Output {
        if self.budget.is_spent() {
            return Err(HtmlRefused::TooComplex);
        }
        Ok(self.tree.into_inner())
    }

    fn parse_error(&self, _: Cow<'static, str>) {}

    fn get_document(&self) -> Handle {
        Self::handle(DOCUMENT)
    }

    fn elem_name<'a>(&'a self, target: &'a Handle) -> &'a QualName {
        &target.name
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> Handle {
        let bytes = name.local.len() + attribute_bytes(&attrs);
        if !self.budget.charge_element(bytes) {
            return self.outside(name);
        }
        let id = self
            .tree
            .borrow_mut()
            .add_element(name.clone(), attrs, &flags);
        Handle { id, name }
    }

    fn create_comment(&self, _: StrTendril) -> Handle {
        self.outside(no_name())
    }

    fn create_pi(&self, _: StrTendril, _: StrTendril) -> Handle {
        self.outside(no_name())
    }

    fn append(&self, parent: &Handle, child: NodeOrText<Handle>) {
        let Some(mut tree) = self.tree() else {
            return;
        };
        match child {
            NodeOrText::AppendNode(node) => tree.append(parent.id, node.id),
            NodeOrText::AppendText(text) => tree.append_text(parent.id, text),
        }
    }

    fn append_based_on_parent_node(
        &self,
        element: &Handle,
        prev_element: &Handle,
        child: NodeOrText<Handle>,
    ) {
        if self.tree.borrow().has_parent(element.id) {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev_element, child);
        }
    }

    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}

    fn get_template_contents(&self, target: &Handle) -> Handle {
        let contents = self.tree.borrow().template_contents(target.id);
        contents.map_or_else(|| self.outside(no_name()), Self::handle)
    }

    fn same_node(&self, x: &Handle, y: &Handle) -> bool {
        x.id == y.id
    }

    fn set_quirks_mode(&self, _: QuirksMode) {}

    fn append_before_sibling(&self, sibling: &Handle, child: NodeOrText<Handle>) {
        let Some(mut tree) = self.tree() else {
            return;
        };
        match child {
            NodeOrText::AppendNode(node) => tree.insert_before(sibling.id, node.id),
            NodeOrText::AppendText(text) => tree.insert_text_before(sibling.id, text),
        }
    }

    fn add_attrs_if_missing(&self, target: &Handle, attrs: Vec<Attribute>) {
        let existing = self.tree.borrow().attribute_count(target.id);
        let work = self.budget.charge_work(existing + attrs.len());
        if work && self.budget.charge_markup(attribute_bytes(&attrs)) {
            self.tree
                .borrow_mut()
                .add_attrs_if_missing(target.id, attrs);
        }
    }

    fn remove_from_parent(&self, target: &Handle) {
        if let Some(mut tree) = self.tree() {
            tree.detach(target.id);
        }
    }

    fn reparent_children(&self, node: &Handle, new_parent: &Handle) {
        let Some(mut tree) = self.tree() else {
            return;
        };
        let moved = tree.reparent_children(node.id, new_parent.id);
        drop(tree);
        self.budget.charge_work(moved);
    }

    fn is_mathml_annotation_xml_integration_point(&self, handle: &Handle) -> bool {
        self.tree.borrow().is_integration_point(handle.id)
    }

    /// A `<template shadowrootmode>` stays an ordinary template, whose
    /// contents are left out.
    fn allow_declarative_shadow_roots(&self, _: &Handle) -> bool {
        false
    }
}
