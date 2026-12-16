use super::{
    MAX_EFFECTS, MAX_PENDING_BYTES,
    backend::{Error, Outcome},
};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndpointLimits {
    pub max_request_bytes: usize,
    pub max_reply_bytes: usize,
    pub max_in_flight: usize,
    pub max_queued_bytes: usize,
}

impl Default for EndpointLimits {
    fn default() -> Self {
        Self {
            max_request_bytes: glui_vm::JSON_BYTE_LIMIT,
            max_reply_bytes: glui_vm::JSON_BYTE_LIMIT,
            max_in_flight: 32,
            max_queued_bytes: MAX_PENDING_BYTES,
        }
    }
}

impl EndpointLimits {
    pub fn validate(self) -> Outcome<()> {
        if !(1..=MAX_EFFECTS).contains(&self.max_in_flight)
            || self.max_request_bytes > glui_vm::JSON_BYTE_LIMIT
            || self.max_reply_bytes > glui_vm::JSON_BYTE_LIMIT
            || self.max_queued_bytes > MAX_PENDING_BYTES
        {
            return Err(Error::InvalidRequest("invalid host endpoint limits".into()));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutionPolicy {
    ShortCpu,
    BoundedWorker,
    Service,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayloadKind {
    Text,
    Bytes,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndpointSpec {
    pub limits: EndpointLimits,
    pub execution: ExecutionPolicy,
    pub payload: PayloadKind,
}

/// None means unrestricted; an empty set grants nothing.
#[derive(Clone)]
pub(super) struct HostAccess {
    package: Option<HashSet<String>>,
    policy: Option<HashSet<String>>,
    revoked: HashSet<String>,
}

impl Default for HostAccess {
    fn default() -> Self {
        Self {
            package: Some(HashSet::new()),
            policy: None,
            revoked: HashSet::new(),
        }
    }
}
impl HostAccess {
    pub fn set_package(&mut self, grants: &[String]) {
        let names: HashSet<_> = grants
            .iter()
            .filter_map(|g| g.strip_prefix("host:").map(str::to_owned))
            .collect();
        self.package = if !grants.iter().any(|g| g == "host") {
            Some(HashSet::new())
        } else {
            (!names.is_empty()).then_some(names)
        };
    }
    pub fn set_policy(&mut self, names: Option<HashSet<String>>) {
        self.policy = names;
        self.revoked.clear();
    }
    pub fn revoke(&mut self, name: &str) {
        self.revoked.insert(name.to_owned());
    }
    pub fn allows(&self, name: &str) -> bool {
        !self.revoked.contains(name)
            && self.package.as_ref().is_none_or(|p| p.contains(name))
            && self.policy.as_ref().is_none_or(|p| p.contains(name))
    }
}
