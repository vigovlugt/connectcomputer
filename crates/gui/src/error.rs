use std::error::Error as StdError;

use connect_computer_core::Error;

pub fn describe(error: &dyn StdError) -> String {
    let mut description = error.to_string();
    let mut source = error.source();
    while let Some(error) = source {
        description.push_str(&format!(": {error}"));
        source = error.source();
    }
    description
}

pub fn friendly(error: &Error) -> String {
    match error {
        Error::HandshakeTimeout => {
            "The computer didn't respond. Make sure it's hosting and try again.".into()
        }
        Error::NotAllowedByHost => {
            "This computer isn't on the host's allow list. Share your computer ID with them so they can allow it.".into()
        }
        Error::Listen { port, source } => match source.kind() {
            std::io::ErrorKind::AddrInUse => {
                format!("Port {port} is already in use on this computer")
            }
            std::io::ErrorKind::PermissionDenied => {
                format!("Not permitted to use port {port}, try one above 1024")
            }
            _ => sentence(&describe(error)),
        },
        _ => sentence(&describe(error)),
    }
}

fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}
