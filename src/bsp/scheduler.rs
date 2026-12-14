/// Transport-independent single-flight scheduler. The caller owns worker transport.
pub struct Scheduler<Q, R> {
    revision: u64,
    pending: Option<(u64, Q)>,
    running: Option<u64>,
    committed: Option<(u64, R)>,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Completion {
    Applied,
    Stale,
    Failed,
    Unexpected,
}
impl<Q, R> Default for Scheduler<Q, R> {
    fn default() -> Self {
        Self {
            revision: 0,
            pending: None,
            running: None,
            committed: None,
        }
    }
}
impl<Q, R> Scheduler<Q, R> {
    pub fn submit(&mut self, request: Q) -> Result<u64, &'static str> {
        let revision = self.revision.checked_add(1).ok_or("revision exhausted")?;
        self.revision = revision;
        self.pending = Some((revision, request));
        Ok(revision)
    }
    pub fn dispatch(&mut self) -> Option<(u64, Q)> {
        if self.running.is_some() {
            return None;
        }
        let (id, request) = self.pending.take()?;
        self.running = Some(id);
        Some((id, request))
    }
    pub fn complete<E>(&mut self, id: u64, result: Result<R, E>) -> Completion {
        if self.running != Some(id) {
            return Completion::Unexpected;
        }
        self.running = None;
        if id != self.revision {
            return Completion::Stale;
        }
        match result {
            Ok(value) => {
                self.committed = Some((id, value));
                Completion::Applied
            }
            Err(_) => Completion::Failed,
        }
    }
    pub fn committed(&self) -> Option<(u64, &R)> {
        self.committed.as_ref().map(|(id, r)| (*id, r))
    }
    pub fn busy(&self) -> bool {
        self.running.is_some() || self.pending.is_some()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn latest_wins_and_failure_preserves_result() {
        let mut s = Scheduler::<i32, i32>::default();
        let a = s.submit(10).unwrap();
        assert_eq!(s.dispatch(), Some((a, 10)));
        assert_eq!(s.complete(a, Ok::<_, ()>(100)), Completion::Applied);
        let b = s.submit(20).unwrap();
        s.dispatch().unwrap();
        s.submit(30).unwrap();
        let d = s.submit(40).unwrap();
        assert!(s.dispatch().is_none());
        assert_eq!(s.complete(d, Ok::<_, ()>(400)), Completion::Unexpected);
        assert_eq!(s.complete(b, Ok::<_, ()>(200)), Completion::Stale);
        assert_eq!(s.dispatch(), Some((d, 40)));
        assert_eq!(
            s.complete(d, Err::<i32, _>("worker failed")),
            Completion::Failed
        );
        assert_eq!(s.committed(), Some((a, &100)));
        assert!(!s.busy());
        let e = s.submit(50).unwrap();
        s.dispatch().unwrap();
        assert_eq!(s.complete(e, Ok::<_, ()>(500)), Completion::Applied);
        assert_eq!(s.committed(), Some((e, &500)));
    }
}
