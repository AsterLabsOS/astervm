//! Anti-habituation policy for permission prompts.
//!
//! The broker never grants anything. It decides whether a request may be shown,
//! coalesces identical requests through the runtime's grant cache, enforces a
//! cooldown after denial, and limits how many distinct prompts one app launch
//! may raise.

use crate::host::{ConsentDecision, ConsentRequest};
use alloc::string::String;
use alloc::vec::Vec;

const MAX_RECORDS: usize = 64;
const MAX_DENIED: usize = 64;

#[derive(Clone, Debug)]
pub struct ConsentRecord {
    pub at_ms: u64,
    pub app_id: String,
    pub permission: String,
    pub resource: String,
    pub allowed: bool,
}

pub struct ConsentBroker {
    cooldown_ms: u64,
    max_prompts: u32,
    prompts: u32,
    visible: bool,
    denied: Vec<(String, u64)>,
    records: Vec<ConsentRecord>,
}

impl ConsentBroker {
    pub fn new(cooldown_ms: u64, max_prompts: u32) -> Self {
        Self {
            cooldown_ms,
            max_prompts,
            prompts: 0,
            visible: false,
            denied: Vec::new(),
            records: Vec::new(),
        }
    }

    pub fn prompts(&self) -> u32 {
        self.prompts
    }

    pub fn records(&self) -> &[ConsentRecord] {
        &self.records
    }

    fn key(request: &ConsentRequest) -> String {
        let mut key = String::with_capacity(
            request.app_id.len() + request.permission.len() + request.resource.len() + 2,
        );
        key.push_str(&request.app_id);
        key.push(':');
        key.push_str(&request.permission);
        key.push(':');
        key.push_str(&request.resource);
        key
    }

    /// Present a request, or suppress it under the anti-habituation rules.
    pub fn authorize<F>(
        &mut self,
        request: &ConsentRequest,
        now_ms: u64,
        present: F,
    ) -> ConsentDecision
    where
        F: FnOnce(&ConsentRequest) -> ConsentDecision,
    {
        let key = Self::key(request);

        let recently_denied = self
            .denied
            .iter()
            .rev()
            .find(|(denied_key, _)| denied_key == &key)
            .is_some_and(|(_, at)| now_ms.saturating_sub(*at) < self.cooldown_ms);
        if recently_denied {
            return ConsentDecision::Deny;
        }

        if self.visible || self.prompts >= self.max_prompts {
            return ConsentDecision::Deny;
        }

        self.visible = true;
        self.prompts = self.prompts.saturating_add(1);
        let decision = present(request);
        self.visible = false;

        if decision == ConsentDecision::Deny {
            if let Some(entry) = self
                .denied
                .iter_mut()
                .find(|(denied_key, _)| denied_key == &key)
            {
                entry.1 = now_ms;
            } else {
                if self.denied.len() >= MAX_DENIED {
                    self.denied.remove(0);
                }
                self.denied.push((key, now_ms));
            }
        } else {
            self.denied.retain(|(denied_key, _)| denied_key != &key);
        }

        if self.records.len() >= MAX_RECORDS {
            self.records.remove(0);
        }
        self.records.push(ConsentRecord {
            at_ms: now_ms,
            app_id: request.app_id.clone(),
            permission: request.permission.clone(),
            resource: request.resource.clone(),
            allowed: decision == ConsentDecision::Allow,
        });

        decision
    }
}
