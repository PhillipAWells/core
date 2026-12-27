//! The pass/fail list of a contract suite.

use std::fmt;

/// The result of one named check in a [`ContractReport`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractOutcome {
    /// The check's name.
    pub name: String,
    /// `None` when the check passed, otherwise the failure reason.
    pub failure: Option<String>,
}

impl ContractOutcome {
    /// Whether the check passed.
    pub fn passed(&self) -> bool {
        self.failure.is_none()
    }
}

/// An ordered list of check outcomes for one contract suite.
///
/// A contract suite runs the same checks against any implementation of a trait. It records each
/// check here instead of panicking at the first failure, so one run reports every failing check.
/// Outcomes keep the order in which they were recorded.
///
/// ```
/// use pawells_common::testing::ContractReport;
///
/// let mut report = ContractReport::new("store");
/// report.pass("insert");
/// report.check("find", Err("missing row".to_string()));
/// assert_eq!((report.passed(), report.failed()), (1, 1));
/// assert!(!report.is_success());
/// assert!(report.to_string().contains("FAIL find: missing row"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractReport {
    suite: String,
    outcomes: Vec<ContractOutcome>,
}

impl ContractReport {
    /// An empty report for the suite `suite`.
    #[must_use]
    pub fn new(suite: impl Into<String>) -> Self {
        Self {
            suite: suite.into(),
            outcomes: Vec::new(),
        }
    }

    /// The suite name.
    #[must_use]
    pub fn suite(&self) -> &str {
        &self.suite
    }

    /// Records a passing check.
    pub fn pass(&mut self, name: impl Into<String>) {
        self.outcomes.push(ContractOutcome {
            name: name.into(),
            failure: None,
        });
    }

    /// Records a failing check with its reason.
    pub fn fail(&mut self, name: impl Into<String>, reason: impl Into<String>) {
        self.outcomes.push(ContractOutcome {
            name: name.into(),
            failure: Some(reason.into()),
        });
    }

    /// Records `Ok` as a pass and `Err(reason)` as a failure.
    pub fn check(&mut self, name: impl Into<String>, result: Result<(), String>) {
        match result {
            Ok(()) => self.pass(name),
            Err(reason) => self.fail(name, reason),
        }
    }

    /// All outcomes in recorded order.
    #[must_use]
    pub fn outcomes(&self) -> &[ContractOutcome] {
        &self.outcomes
    }

    /// The failing outcomes, in recorded order.
    pub fn failures(&self) -> impl Iterator<Item = &ContractOutcome> {
        self.outcomes.iter().filter(|o| !o.passed())
    }

    /// The number of passing checks.
    #[must_use]
    pub fn passed(&self) -> usize {
        self.outcomes.iter().filter(|o| o.passed()).count()
    }

    /// The number of failing checks.
    #[must_use]
    pub fn failed(&self) -> usize {
        self.outcomes.len() - self.passed()
    }

    /// Whether no check failed. An empty report is a success; use [`len`](Self::len) to guard
    /// against a suite that ran nothing.
    pub fn is_success(&self) -> bool {
        self.failed() == 0
    }

    /// The number of recorded checks.
    #[must_use]
    pub fn len(&self) -> usize {
        self.outcomes.len()
    }

    /// Whether no check was recorded.
    pub fn is_empty(&self) -> bool {
        self.outcomes.is_empty()
    }

    /// Panics with the full report when any check failed.
    ///
    /// # Panics
    ///
    /// When [`is_success`](Self::is_success) is false.
    #[track_caller]
    pub fn assert_success(&self) {
        assert!(self.is_success(), "{self}");
    }
}

impl fmt::Display for ContractReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "contract suite {}: {} passed, {} failed",
            self.suite,
            self.passed(),
            self.failed()
        )?;
        for outcome in self.failures() {
            if let Some(reason) = &outcome.failure {
                write!(f, "\n  FAIL {}: {reason}", outcome.name)?;
            }
        }
        Ok(())
    }
}
