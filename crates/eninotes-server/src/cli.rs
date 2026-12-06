//! Command line. The only environment variable the server reads is `VAULT_TOKEN`.

use std::net::SocketAddr;

pub const USAGE: &str =
    "usage: eninotes-server --vault-addr <url> --vault-path <mount/name> [--listen <ip:port>]";

#[derive(Debug)]
pub struct Options {
    pub vault_addr: String,
    pub vault_path: String,
    pub listen: SocketAddr,
}

impl Options {
    pub fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut vault_addr = None;
        let mut vault_path = None;
        let mut listen = SocketAddr::from(([127, 0, 0, 1], 8080));
        while let Some(name) = args.next() {
            let mut value = || args.next().ok_or(format!("{name} needs a value"));
            match name.as_str() {
                "--vault-addr" => vault_addr = Some(value()?),
                "--vault-path" => vault_path = Some(value()?),
                "--listen" => {
                    listen = value()?
                        .parse()
                        .map_err(|_| "--listen must be <ip:port>".to_owned())?;
                }
                _ => return Err(format!("unknown argument {name}")),
            }
        }
        Ok(Self {
            vault_addr: vault_addr.ok_or("--vault-addr is required")?,
            vault_path: vault_path.ok_or("--vault-path is required")?,
            listen,
        })
    }
}
