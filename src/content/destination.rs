#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Destination {
    #[default]
    LocalDefault,
    LocalDevice(String),
}

impl Destination {
    pub fn parse(saved: &str) -> Self {
        if saved.is_empty()
            || saved.starts_with("remote:")
            || saved.starts_with("airplay:")
            || saved.starts_with("chromecast:")
        {
            Self::default()
        } else {
            Self::LocalDevice(saved.to_owned())
        }
    }

    pub fn key(&self) -> String {
        match self {
            Self::LocalDefault => String::new(),
            Self::LocalDevice(id) => id.clone(),
        }
    }

    pub fn device_id(&self) -> Option<&str> {
        match self {
            Self::LocalDefault => None,
            Self::LocalDevice(id) => Some(id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_network_outputs_migrate_to_local_default() {
        for saved in [
            "",
            "remote:airplay:5caafd0a1b2c",
            "remote:chromecast:0123456789abcdef",
            "remote:unknown:value",
            "airplay:5CAAFD0A1B2C@Living Room._raop._tcp.local.",
            "chromecast:0123456789abcdef",
        ] {
            assert_eq!(
                Destination::parse(saved),
                Destination::LocalDefault,
                "{saved}"
            );
        }
    }

    #[test]
    fn local_destination_saves_and_reads_back() {
        for destination in [
            Destination::LocalDefault,
            Destination::LocalDevice("wasapi:{abc}".into()),
        ] {
            assert_eq!(Destination::parse(&destination.key()), destination);
        }
        assert_eq!(Destination::LocalDefault.key(), "");
        assert_eq!(
            Destination::LocalDevice("wasapi:{abc}".into()).key(),
            "wasapi:{abc}"
        );
        assert_eq!(
            Destination::LocalDevice("wasapi:{abc}".into()).device_id(),
            Some("wasapi:{abc}")
        );
    }
}
