//! The MAC port family's object verb: the config of a `dpmac`'s label.
//!
//! A dpmac is born with the board, so it is never created or destroyed here
//! (object-mutations design D7).

use crate::orchestration::mutation::lifecycle::label_config;

/// The MAC port family, `dpmac`.
pub struct MacPorts;

label_config!(MacPorts);

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::contract::{ActObject, ActVerb};
    use dpaa2_api::core::error::Error;
    use dpaa2_api::core::family::Family;
    use dpaa2_api::core::model::ObjectRef;
    use dpaa2_api::core::types::ConstructName;
    use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};

    use super::*;

    use crate::orchestration::mutation::{Config, LabelOperands, holding};
    use crate::orchestration::run::Run;

    const PORT: ObjectRef = ObjectRef::new(Family::Dpmac, 7);

    /// A fake board whose root lists `dpmac.7`.
    fn board() -> FakeBackend {
        FakeBackend::new().with_pool_object(
            FakeBackend::DEFAULT_ROOT,
            ObservedPoolObject {
                object: PORT,
                label: RawLabel::from(""),
                plugged: true,
                drawn: false,
            },
        )
    }

    fn labelled(object: ObjectRef) -> LabelOperands {
        LabelOperands {
            object,
            label: ConstructName::from("uplink"),
        }
    }

    #[test]
    fn a_config_relabels_the_port() {
        let fake = board();
        MacPorts::config(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &labelled(PORT),
        )
        .expect("the config");
        let (_, row) = holding(&fake, PORT).expect("the listings").expect("listed");
        assert_eq!(row.label.as_str(), "uplink");
    }

    #[test]
    fn a_config_of_a_port_no_container_holds_sends_nothing() {
        let fake = board();
        let absent = ObjectRef::new(Family::Dpmac, 9);
        let Err(error) = MacPorts::config(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &labelled(absent),
        ) else {
            panic!("expected a failure");
        };
        let act = error.act.as_ref().expect("a failed verb names its act");
        assert_eq!(act.verb, ActVerb::Config);
        assert_eq!(act.object, ActObject::Existing(absent));
        assert!(
            matches!(&error.cause, Error::Backend(detail) if detail.starts_with("no container holds"))
        );
    }
}
