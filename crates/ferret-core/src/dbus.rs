//! Calls to the services of a Linux desktop.
use std::collections::HashMap;
use std::time::Duration;

use zbus::zvariant::{DynamicType, Type};
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Variant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bus {
    /// Of the user.
    Session,
    /// Of the computer.
    System,
}

/// What a service refused: the name of the error, and what it says to a person.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Refused {
    pub name: String,
    pub text: String,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.text.is_empty() { &self.name } else { &self.text })
    }
}

impl From<zbus::Error> for Refused {
    fn from(e: zbus::Error) -> Self {
        match e {
            zbus::Error::MethodError(name, text, _) => Self {
                name: name.to_string(),
                text: text.unwrap_or_default(),
            },
            other => Self {
                name: String::new(),
                text: other.to_string(),
            },
        }
    }
}

/// An open line to a bus.
pub struct Line {
    runtime: tokio::runtime::Runtime,
    connection: Connection,
}

pub type Options<'a> = HashMap<&'a str, Variant<'a>>;

/// Where a method is.
#[derive(Clone, Copy, Debug)]
pub struct At<'a> {
    pub service: &'a str,
    pub path: &'a str,
    pub interface: &'a str,
}

impl Line {
    pub fn open(bus: Bus) -> Result<Self, Refused> {
        let text = |e: std::io::Error| Refused {
            name: String::new(),
            text: e.to_string(),
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .map_err(text)?;
        let connection = runtime.block_on(async {
            let open = async {
                match bus {
                    Bus::Session => Connection::session().await,
                    Bus::System => Connection::system().await,
                }
            };
            tokio::time::timeout(Duration::from_secs(5), open).await
        });
        Ok(Self {
            connection: connection.map_err(|_| late())??,
            runtime,
        })
    }

    pub fn call<B, R>(&self, at: At<'_>, method: &str, body: &B, wait: Duration) -> Result<R, Refused>
    where
        B: serde::Serialize + DynamicType,
        R: serde::de::DeserializeOwned + Type,
    {
        self.runtime.block_on(async {
            let call = self
                .connection
                .call_method(Some(at.service), at.path, Some(at.interface), method, body);
            let reply = tokio::time::timeout(wait, call).await.map_err(|_| late())??;
            Ok(reply.body().deserialize::<R>()?)
        })
    }

    /// The interfaces of each object of a service, with their properties.
    pub fn objects(&self, service: &str, path: &str) -> Result<Objects, Refused> {
        let at = At {
            service,
            path,
            interface: "org.freedesktop.DBus.ObjectManager",
        };
        self.call(at, "GetManagedObjects", &(), Duration::from_secs(10))
    }

    /// Whether a service is running now.
    pub fn runs(&self, service: &str) -> bool {
        self.listed(service, &["ListNames"])
    }

    /// Whether a service is running, or begins when it is called.
    pub fn offers(&self, service: &str) -> bool {
        self.listed(service, &["ListActivatableNames", "ListNames"])
    }

    fn listed(&self, service: &str, lists: &[&str]) -> bool {
        let at = At {
            service: "org.freedesktop.DBus",
            path: "/org/freedesktop/DBus",
            interface: "org.freedesktop.DBus",
        };
        lists.iter().any(|list| {
            let names: Result<Vec<String>, _> = self.call(at, list, &(), Duration::from_secs(3));
            names.is_ok_and(|n| n.iter().any(|n| n == service))
        })
    }
}

pub type Properties = HashMap<String, OwnedVariant>;
pub type Objects = HashMap<OwnedObjectPath, HashMap<String, Properties>>;

fn late() -> Refused {
    Refused {
        name: "timeout".into(),
        text: crate::i18n::tr("No answer from the system.").into(),
    }
}
