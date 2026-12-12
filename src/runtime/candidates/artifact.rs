use sha2::{Digest, Sha256};

// Same length-prefixed fields as schema.mjs, with the executable bytes in the script slot.
pub fn digest(
    version: u32,
    protocol: &str,
    codec: &str,
    script: &[u8],
    css: &str,
    classes: &[&str],
) -> String {
    let mut hash = Sha256::new();
    let version = version.to_string();
    for part in [
        version.as_bytes(),
        protocol.as_bytes(),
        codec.as_bytes(),
        script,
        css.as_bytes(),
    ]
    .into_iter()
    .chain(classes.iter().map(|s| s.as_bytes()))
    {
        hash.update(format!("{}:", part.len()));
        hash.update(part);
    }
    format!("{:x}", hash.finalize())
}
