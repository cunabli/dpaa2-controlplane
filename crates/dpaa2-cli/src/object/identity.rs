//! An object's identity as the operator writes it, `family.N` or `family.N.I`
//! (nested-cli task 5.1; nested-cli design D4).

use std::fmt;

use dpaa2_api::core::family::{ALL_FAMILIES, Family};
use dpaa2_api::core::model::ObjectRef;
use serde::ser::{SerializeStruct, Serializer};

use crate::report::Value;

/// One object, or one interface of a multi-port object.
///
/// `identity = family "." 1*DIGIT [ "." 1*DIGIT ]`
///
/// In JSON it is its parts, `family` and `id`; a report flattens them into the record that
/// holds it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Identity {
    /// The object.
    pub object: ObjectRef,
    /// The interface meant, when the identity names one.
    pub interface: Option<u32>,
}

impl Identity {
    /// The identity of `object` itself.
    #[must_use]
    pub fn of(object: ObjectRef) -> Self {
        Self {
            object,
            interface: None,
        }
    }

    /// Reads `text` as `family.N` or `family.N.I`, or says in plain words why it cannot.
    fn parse(text: &str) -> Result<Self, String> {
        let form = "an object is written family.N, such as dprc.1";
        let mut parts = text.split('.');
        let name = parts.next().unwrap_or_default();
        let number = |part: Option<&str>| {
            part.filter(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|digits| digits.parse::<u32>().ok())
        };
        let (Some(ordinal), interface, None) = (number(parts.next()), parts.next(), parts.next())
        else {
            return Err(form.to_owned());
        };
        let interface = match interface {
            None => None,
            Some(part) => Some(number(Some(part)).ok_or_else(|| form.to_owned())?),
        };
        let Some(family) = ALL_FAMILIES
            .into_iter()
            .find(|family| family.as_str() == name)
        else {
            return Err(format!("{name} is not an object family; {form}"));
        };
        Ok(Self {
            object: ObjectRef::new(family, ordinal),
            interface,
        })
    }
}

/// The parser of an identity of `family` with no interface, for an argument of a command of
/// that family; clap reports its refusal as a usage error.
pub(crate) fn of(family: Family) -> impl Fn(&str) -> Result<Identity, String> + Clone {
    move |text: &str| {
        let identity = Identity::parse(text)?;
        let own = identity.object.family();
        if own != family {
            return Err(format!(
                "{} is a {own}; it must be a {family}, written {family}.N",
                identity.object
            ));
        }
        if identity.interface.is_some() {
            return Err(format!(
                "a {family} has no interfaces; it is written {family}.N"
            ));
        }
        Ok(identity)
    }
}

/// Reads `text` as an object of any family, with no interface, for an argument that acts on
/// an object of any family; clap reports its refusal as a usage error.
pub(crate) fn any(text: &str) -> Result<Identity, String> {
    let identity = Identity::parse(text)?;
    if identity.interface.is_some() {
        return Err(format!(
            "{text} names an interface; an object is written family.N"
        ));
    }
    Ok(identity)
}

impl fmt::Display for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.interface {
            Some(interface) => write!(f, "{}.{interface}", self.object),
            None => write!(f, "{}", self.object),
        }
    }
}

impl Value for Identity {
    fn cell(&self) -> String {
        self.to_string()
    }
}

impl serde::Serialize for Identity {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut parts = serializer.serialize_struct("Identity", 2)?;
        parts.serialize_field("family", self.object.family().as_str())?;
        parts.serialize_field("id", &self.to_string())?;
        parts.end()
    }
}
