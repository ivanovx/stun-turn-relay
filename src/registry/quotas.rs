use crate::error::TurnError;
use std::collections::HashMap;
use std::sync::Arc;

/// Limits on concurrent allocations: global and per user.
pub(super) struct Quotas {
    max_total: usize,
    max_per_user: usize,
    total: usize,
    per_user: HashMap<Arc<str>, usize>,
}

impl Quotas {
    pub fn new(max_total: usize, max_per_user: usize) -> Self {
        Quotas {
            max_total,
            max_per_user,
            total: 0,
            per_user: HashMap::new(),
        }
    }

    /// Whether `user_id` may open one more allocation.
    pub fn check(&self, user_id: &str) -> Result<(), TurnError> {
        if self.total >= self.max_total {
            return Err(TurnError::InsufficientCapacity);
        }
        if self.per_user.get(user_id).copied().unwrap_or(0) >= self.max_per_user {
            return Err(TurnError::QuotaExceeded);
        }
        Ok(())
    }

    pub fn opened(&mut self, user_id: Arc<str>) {
        self.total += 1;
        *self.per_user.entry(user_id).or_insert(0) += 1;
    }

    pub fn closed(&mut self, user_id: &str) {
        self.total -= 1;
        if let Some(count) = self.per_user.get_mut(user_id) {
            *count -= 1;
            if *count == 0 {
                self.per_user.remove(user_id);
            }
        }
    }
}
