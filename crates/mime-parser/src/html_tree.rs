//! The tree that `html5ever` builds through the budgeted sink
//! (`html_sink.rs`); `html_write.rs` writes it back out as HTML.
//!
//! Nodes live in one arena and link to each other by index, so every
//! change the tree builder asks for is O(1) except moving all children of
//! a node (O(children), charged to the budget by the sink), and dropping
//! or walking a deep tree needs no recursion. Only what the cleaner
//! keeps is stored: comments, processing instructions and the doctype
//! are dropped as they come (`ammonia` drops them too), and a
//! `<template>`'s contents go to a fragment that is never written out (as
//! in `ammonia`, whose tree keeps them out of the element's children).

use std::collections::HashSet;

use html5ever::tendril::StrTendril;
use html5ever::tree_builder::ElementFlags;
use html5ever::{Attribute, QualName};

/// A node's place in the arena.
pub(crate) type NodeId = usize;

/// The document node, the root of the tree.
pub(crate) const DOCUMENT: NodeId = 0;

/// What a node is.
enum Data {
    Document,
    /// A `<template>`'s contents, kept out of the output.
    Fragment,
    Element {
        name: QualName,
        attrs: Vec<Attribute>,
        template: Option<NodeId>,
        /// A MathML `annotation-xml` whose content is HTML; the tree
        /// builder asks, and `ammonia`'s tree answers it too.
        integration_point: bool,
    },
    Text(StrTendril),
}

/// A node's neighbours.
#[derive(Default, Clone, Copy)]
struct Links {
    parent: Option<NodeId>,
    first_child: Option<NodeId>,
    last_child: Option<NodeId>,
    previous: Option<NodeId>,
    next: Option<NodeId>,
}

struct Node {
    data: Data,
    links: Links,
}

/// An HTML tree. Ids that are not in the arena (the sink gives those to
/// elements made after the budget ran out) are ignored by every method.
pub(crate) struct Tree {
    nodes: Vec<Node>,
}

impl Tree {
    /// A tree with only the document node.
    pub fn new() -> Self {
        Self {
            nodes: vec![Node {
                data: Data::Document,
                links: Links::default(),
            }],
        }
    }

    /// Adds a detached element; a `<template>` gets its contents fragment.
    pub fn add_element(
        &mut self,
        name: QualName,
        attrs: Vec<Attribute>,
        flags: &ElementFlags,
    ) -> NodeId {
        let template = flags.template.then(|| self.add(Data::Fragment));
        self.add(Data::Element {
            name,
            attrs,
            template,
            integration_point: flags.mathml_annotation_xml_integration_point,
        })
    }

    /// The contents fragment of a `<template>`.
    pub fn template_contents(&self, id: NodeId) -> Option<NodeId> {
        match self.nodes.get(id)?.data {
            Data::Element { template, .. } => template,
            _ => None,
        }
    }

    /// Whether the element is a MathML `annotation-xml` holding HTML.
    pub fn is_integration_point(&self, id: NodeId) -> bool {
        match self.nodes.get(id).map(|node| &node.data) {
            Some(Data::Element {
                integration_point, ..
            }) => *integration_point,
            _ => false,
        }
    }

    /// Whether the node is in the tree and has a parent.
    pub fn has_parent(&self, id: NodeId) -> bool {
        self.nodes
            .get(id)
            .is_some_and(|node| node.links.parent.is_some())
    }

    /// Makes `child` the last child of `parent`.
    pub fn append(&mut self, parent: NodeId, child: NodeId) {
        if !self.contains(parent) || !self.contains(child) {
            return;
        }
        self.detach(child);
        let previous = self.nodes[parent].links.last_child;
        self.link(child, parent, previous, None);
    }

    /// Adds text at the end of `parent`, joined to a text node there.
    pub fn append_text(&mut self, parent: NodeId, text: StrTendril) {
        let Some(node) = self.nodes.get(parent) else {
            return;
        };
        if let Some(last) = node.links.last_child
            && let Data::Text(existing) = &mut self.nodes[last].data
        {
            existing.push_tendril(&text);
            return;
        }
        let child = self.add(Data::Text(text));
        self.append(parent, child);
    }

    /// Puts `child` right before `sibling`.
    pub fn insert_before(&mut self, sibling: NodeId, child: NodeId) {
        if !self.contains(child) {
            return;
        }
        let Some(&Node { links, .. }) = self.nodes.get(sibling) else {
            return;
        };
        let Some(parent) = links.parent else {
            return;
        };
        self.detach(child);
        // `child` may have been `sibling`'s neighbour: read the links again.
        let previous = self.nodes[sibling].links.previous;
        self.link(child, parent, previous, Some(sibling));
    }

    /// Adds text right before `sibling`, joined to a text node there.
    pub fn insert_text_before(&mut self, sibling: NodeId, text: StrTendril) {
        let Some(node) = self.nodes.get(sibling) else {
            return;
        };
        if node.links.parent.is_none() {
            return;
        }
        if let Some(previous) = node.links.previous
            && let Data::Text(existing) = &mut self.nodes[previous].data
        {
            existing.push_tendril(&text);
            return;
        }
        let child = self.add(Data::Text(text));
        self.insert_before(sibling, child);
    }

    /// Takes the node out of its parent.
    pub fn detach(&mut self, id: NodeId) {
        let Some(&Node { links, .. }) = self.nodes.get(id) else {
            return;
        };
        let Some(parent) = links.parent else {
            return;
        };
        match links.previous {
            Some(previous) => self.nodes[previous].links.next = links.next,
            None => self.nodes[parent].links.first_child = links.next,
        }
        match links.next {
            Some(next) => self.nodes[next].links.previous = links.previous,
            None => self.nodes[parent].links.last_child = links.previous,
        }
        let links = &mut self.nodes[id].links;
        (links.parent, links.previous, links.next) = (None, None, None);
    }

    /// Moves all children of `from` to the end of `to`; returns how many.
    pub fn reparent_children(&mut self, from: NodeId, to: NodeId) -> usize {
        if !self.contains(from) || !self.contains(to) {
            return 0;
        }
        let mut moved = 0;
        while let Some(child) = self.nodes[from].links.first_child {
            self.append(to, child);
            moved += 1;
        }
        moved
    }

    /// How many attributes the element has.
    pub fn attribute_count(&self, id: NodeId) -> usize {
        match self.nodes.get(id).map(|node| &node.data) {
            Some(Data::Element { attrs, .. }) => attrs.len(),
            _ => 0,
        }
    }

    /// Adds each attribute the element does not have yet.
    pub fn add_attrs_if_missing(&mut self, id: NodeId, new: Vec<Attribute>) {
        let Some(Data::Element { attrs, .. }) = self.nodes.get_mut(id).map(|node| &mut node.data)
        else {
            return;
        };
        let mut names: HashSet<QualName> = attrs.iter().map(|attr| attr.name.clone()).collect();
        for attr in new {
            if names.insert(attr.name.clone()) {
                attrs.push(attr);
            }
        }
    }

    /// Visits what the parser put in the root `<html>` element, in
    /// document order, with a stack instead of recursion; stops at the
    /// first error.
    pub fn walk<E>(&self, mut visit: impl FnMut(Visit<'_>) -> Result<(), E>) -> Result<(), E> {
        let Some(root) = self.nodes[DOCUMENT].links.first_child else {
            return Ok(());
        };
        let mut steps = Vec::new();
        self.push_children(&mut steps, root);
        while let Some(step) = steps.pop() {
            let (id, closing) = match step {
                Step::Open(id) => (id, false),
                Step::Close(id) => (id, true),
            };
            match &self.nodes[id].data {
                Data::Element { name, .. } if closing => visit(Visit::End(name))?,
                Data::Element { name, attrs, .. } => {
                    visit(Visit::Start(name, attrs))?;
                    steps.push(Step::Close(id));
                    self.push_children(&mut steps, id);
                }
                Data::Text(text) => visit(Visit::Text(text))?,
                Data::Document | Data::Fragment => {}
            }
        }
        Ok(())
    }

    /// Pushes the children of `parent` so that the first is popped first.
    fn push_children(&self, steps: &mut Vec<Step>, parent: NodeId) {
        let mut child = self.nodes[parent].links.last_child;
        while let Some(id) = child {
            steps.push(Step::Open(id));
            child = self.nodes[id].links.previous;
        }
    }

    fn contains(&self, id: NodeId) -> bool {
        id < self.nodes.len()
    }

    fn add(&mut self, data: Data) -> NodeId {
        self.nodes.push(Node {
            data,
            links: Links::default(),
        });
        self.nodes.len() - 1
    }

    /// Links a detached `child` into `parent` between two neighbours.
    fn link(
        &mut self,
        child: NodeId,
        parent: NodeId,
        previous: Option<NodeId>,
        next: Option<NodeId>,
    ) {
        self.nodes[child].links = Links {
            parent: Some(parent),
            previous,
            next,
            ..self.nodes[child].links
        };
        match previous {
            Some(previous) => self.nodes[previous].links.next = Some(child),
            None => self.nodes[parent].links.first_child = Some(child),
        }
        match next {
            Some(next) => self.nodes[next].links.previous = Some(child),
            None => self.nodes[parent].links.last_child = Some(child),
        }
    }
}

/// What [`Tree::walk`] visits.
pub(crate) enum Visit<'a> {
    /// The start of an element.
    Start(&'a QualName, &'a [Attribute]),
    /// Text.
    Text(&'a str),
    /// The end of an element.
    End(&'a QualName),
}

/// A step of a walk.
enum Step {
    Open(NodeId),
    Close(NodeId),
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use html5ever::{local_name, ns};

    pub(crate) fn element(tree: &mut Tree, name: &str) -> NodeId {
        let name = QualName::new(None, ns!(html), name.into());
        tree.add_element(name, Vec::new(), &ElementFlags::default())
    }

    /// A tree with `<html>` under the document, as the parser makes it.
    pub(crate) fn rooted() -> (Tree, NodeId) {
        let mut tree = Tree::new();
        let html = element(&mut tree, "html");
        tree.append(DOCUMENT, html);
        (tree, html)
    }

    fn html(tree: &Tree) -> String {
        crate::html_write::to_html(tree, usize::MAX).unwrap().html
    }

    #[test]
    fn nodes_are_linked_and_moved() {
        let (mut tree, root) = rooted();
        let a = element(&mut tree, "a");
        let b = element(&mut tree, "b");
        let c = element(&mut tree, "i");
        tree.append(root, a);
        tree.append(root, c);
        tree.insert_before(c, b);
        assert_eq!(html(&tree), "<a></a><b></b><i></i>");
        tree.insert_before(a, c);
        assert_eq!(html(&tree), "<i></i><a></a><b></b>");
        tree.detach(a);
        assert_eq!(html(&tree), "<i></i><b></b>");
        tree.append(a, b);
        tree.append_text(a, "x".into());
        assert_eq!(tree.reparent_children(a, c), 2);
        assert_eq!(html(&tree), "<i><b></b>x</i>");
        assert!(!tree.has_parent(a));
    }

    #[test]
    fn neighbouring_text_is_joined() {
        let (mut tree, root) = rooted();
        let b = element(&mut tree, "b");
        tree.append_text(root, "a".into());
        tree.append_text(root, "&".into());
        tree.append(root, b);
        tree.insert_text_before(b, "<".into());
        assert_eq!(html(&tree), "a&amp;&lt;<b></b>");
        assert_eq!(tree.nodes.len(), 4, "one text node");
    }

    #[test]
    fn attributes_are_added_only_if_missing() {
        let (mut tree, root) = rooted();
        let b = element(&mut tree, "b");
        tree.append(root, b);
        let attr = |name: &str, value: &str| Attribute {
            name: QualName::new(None, ns!(), name.into()),
            value: value.into(),
        };
        tree.add_attrs_if_missing(b, vec![attr("id", "1")]);
        tree.add_attrs_if_missing(b, vec![attr("id", "2"), attr("title", "\"")]);
        assert_eq!(tree.attribute_count(b), 2);
        assert_eq!(html(&tree), "<b id=\"1\" title=\"&quot;\"></b>");
    }

    #[test]
    fn template_contents_and_unknown_ids_are_left_out() {
        let (mut tree, root) = rooted();
        let name = QualName::new(None, ns!(html), local_name!("template"));
        let mut flags = ElementFlags::default();
        flags.template = true;
        let template = tree.add_element(name, Vec::new(), &flags);
        tree.append(root, template);
        let contents = tree.template_contents(template).unwrap();
        tree.append_text(contents, "hidden".into());
        let unknown = usize::MAX;
        tree.append(root, unknown);
        tree.append(unknown, template);
        tree.append_text(unknown, "x".into());
        tree.insert_before(unknown, template);
        assert_eq!(html(&tree), "<template></template>");
        assert!(!tree.is_integration_point(template));
        assert!(!tree.is_integration_point(unknown));
    }
}
