//! Transient messages shown in the status bar and the notification list.

use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
	Info,
	Warning,
	Error,
}

impl Severity {
	pub fn label(self) -> &'static str {
		match self {
			Severity::Info => "Info",
			Severity::Warning => "Warning",
			Severity::Error => "Error",
		}
	}
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
	pub severity: Severity,
	pub message: String,
}

#[derive(Clone, Debug)]
pub struct Notifications {
	items: VecDeque<Notification>,
	limit: usize,
}

impl Default for Notifications {
	fn default() -> Self {
		Self::new(50)
	}
}

impl Notifications {
	pub fn new(limit: usize) -> Self {
		Self {
			items: VecDeque::new(),
			limit: limit.max(1),
		}
	}

	pub fn push(&mut self, severity: Severity, message: impl Into<String>) {
		self.items.push_back(Notification {
			severity,
			message: message.into(),
		});
		while self.items.len() > self.limit {
			self.items.pop_front();
		}
	}

	pub fn info(&mut self, message: impl Into<String>) {
		self.push(Severity::Info, message);
	}

	pub fn warn(&mut self, message: impl Into<String>) {
		self.push(Severity::Warning, message);
	}

	pub fn error(&mut self, message: impl Into<String>) {
		self.push(Severity::Error, message);
	}

	/// The message the status bar shows — the most recent one.
	pub fn latest(&self) -> Option<&Notification> {
		self.items.back()
	}

	pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Notification> {
		self.items.iter()
	}

	pub fn len(&self) -> usize {
		self.items.len()
	}

	pub fn is_empty(&self) -> bool {
		self.items.is_empty()
	}

	pub fn clear(&mut self) {
		self.items.clear();
	}

	/// Removes the most recent message, as pressing Escape does.
	pub fn dismiss_latest(&mut self) -> bool {
		self.items.pop_back().is_some()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn messages_are_recorded_in_order() {
		let mut notifications = Notifications::default();
		notifications.info("one");
		notifications.warn("two");
		notifications.error("three");
		assert_eq!(notifications.len(), 3);
		assert_eq!(notifications.latest().unwrap().message, "three");
		assert_eq!(notifications.latest().unwrap().severity, Severity::Error);
	}

	#[test]
	fn the_oldest_messages_are_dropped_past_the_limit() {
		let mut notifications = Notifications::new(3);
		for index in 0..5 {
			notifications.info(format!("message {index}"));
		}
		assert_eq!(notifications.len(), 3);
		assert_eq!(notifications.iter().next().unwrap().message, "message 2");
	}

	#[test]
	fn dismissing_and_clearing() {
		let mut notifications = Notifications::default();
		notifications.info("one");
		notifications.info("two");
		assert!(notifications.dismiss_latest());
		assert_eq!(notifications.latest().unwrap().message, "one");
		notifications.clear();
		assert!(notifications.is_empty());
		assert!(!notifications.dismiss_latest());
	}

	#[test]
	fn severity_labels() {
		assert_eq!(Severity::Info.label(), "Info");
		assert_eq!(Severity::Warning.label(), "Warning");
		assert_eq!(Severity::Error.label(), "Error");
	}

	#[test]
	fn a_zero_limit_is_clamped_to_one() {
		let mut notifications = Notifications::new(0);
		notifications.info("a");
		notifications.info("b");
		assert_eq!(notifications.len(), 1);
		assert_eq!(notifications.latest().unwrap().message, "b");
	}
}
