//! The user's other addresses in an account's form (ADR 0031): a list, and a
//! field to add to it.

use pulse_core::EmailAddress;

use super::account_form::FieldError;

/// The addresses besides the main one. No `Debug`: they are addresses.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct OtherAddresses {
    /// Those in the list.
    pub listed: Vec<EmailAddress>,
    /// What is in the field.
    pub typed: String,
}

impl OtherAddresses {
    /// *Add*: what is typed goes into the list, once.
    ///
    /// # Errors
    ///
    /// If it is empty or no address; it stays in the field then.
    pub fn add(&mut self) -> Result<(), FieldError> {
        if self.typed.trim().is_empty() {
            return Err(FieldError::Required);
        }
        self.listed = self.all()?;
        self.typed.clear();
        Ok(())
    }

    /// Takes the address at `index` off the list.
    pub fn remove(&mut self, index: usize) {
        if index < self.listed.len() {
            self.listed.remove(index);
        }
    }

    /// The addresses to save. What is still in the field counts: the user
    /// need not press *Add* before *Save*.
    ///
    /// # Errors
    ///
    /// If there is something in the field that is no address.
    pub fn all(&self) -> Result<Vec<EmailAddress>, FieldError> {
        let mut all = self.listed.clone();
        if !self.typed.trim().is_empty() {
            let typed = EmailAddress::parse(&self.typed).map_err(|_| FieldError::BadAddress)?;
            if !all.contains(&typed) {
                all.push(typed);
            }
        }
        Ok(all)
    }
}

#[cfg(test)]
mod tests {
    use pulse_core::testing::fixtures::addr;

    use super::*;

    #[test]
    fn an_address_is_added_once() {
        let mut others = OtherAddresses::default();
        assert_eq!(others.add(), Err(FieldError::Required));
        for typed in ["work@pulse.example", " Work@Pulse.example ", "b@x.example"] {
            others.typed = typed.into();
            assert_eq!(others.add(), Ok(()));
            assert!(others.typed.is_empty());
        }
        assert_eq!(
            others.listed,
            [addr("work@pulse.example"), addr("b@x.example")]
        );
        others.remove(0);
        others.remove(7);
        assert_eq!(others.listed, [addr("b@x.example")]);
    }

    #[test]
    fn what_is_left_in_the_field_is_saved_too() {
        let mut others = OtherAddresses {
            listed: vec![addr("b@x.example")],
            typed: "work@".into(),
        };
        assert_eq!(others.all(), Err(FieldError::BadAddress));
        assert_eq!(others.add(), Err(FieldError::BadAddress));
        assert_eq!(others.typed, "work@", "the user can correct it");
        others.typed = "work@pulse.example".into();
        assert_eq!(others.all().map(|all| all.len()), Ok(2));
    }
}
