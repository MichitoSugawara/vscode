//! Fuzzy matching for the command palette and quick open.
//!
//! Scoring follows the same instincts as VS Code's filter: consecutive
//! characters and matches at word boundaries are worth much more than scattered
//! hits, and matches late in a long string are worth less.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
	pub score: i32,
	/// Indices (in `char`s) of the matched characters, for highlighting.
	pub indices: Vec<usize>,
}

const BONUS_CONSECUTIVE: i32 = 8;
const BONUS_WORD_START: i32 = 7;
const BONUS_FIRST_CHAR: i32 = 10;
const BONUS_EXACT_CASE: i32 = 1;
const PENALTY_GAP: i32 = 1;
const MAX_GAP_PENALTY: i32 = 12;

/// Matches `query` against `candidate`, ignoring case.
///
/// Returns `None` when the query is not a subsequence of the candidate. An
/// empty query matches everything with a score of zero.
pub fn fuzzy_match(query: &str, candidate: &str) -> Option<Match> {
	if query.is_empty() {
		return Some(Match {
			score: 0,
			indices: Vec::new(),
		});
	}
	let text: Vec<char> = candidate.chars().collect();
	let needle: Vec<char> = query.chars().collect();
	if needle.len() > text.len() {
		return None;
	}

	let mut indices = Vec::with_capacity(needle.len());
	let mut score = 0i32;
	let mut cursor = 0usize;
	let mut gap_penalty = 0i32;

	for (position, wanted) in needle.iter().enumerate() {
		let wanted_lower = wanted.to_lowercase().next().unwrap_or(*wanted);
		let found = text[cursor..]
			.iter()
			.position(|c| c.to_lowercase().next().unwrap_or(*c) == wanted_lower)
			.map(|offset| cursor + offset)?;

		let gap = found - cursor;
		if gap > 0 || position == 0 {
			// Skipped characters cost, including the run before the first match.
			gap_penalty += (gap as i32 * PENALTY_GAP).min(MAX_GAP_PENALTY);
		} else {
			score += BONUS_CONSECUTIVE;
		}

		if found == 0 {
			score += BONUS_FIRST_CHAR;
		} else if is_word_start(&text, found) {
			score += BONUS_WORD_START;
		}
		if text[found] == *wanted {
			score += BONUS_EXACT_CASE;
		}

		indices.push(found);
		cursor = found + 1;
	}

	// Shorter candidates win when the match quality is otherwise equal.
	let length_penalty = (text.len() as i32 / 8).min(8);
	Some(Match {
		score: score - gap_penalty - length_penalty,
		indices,
	})
}

fn is_word_start(text: &[char], index: usize) -> bool {
	if index == 0 {
		return true;
	}
	let previous = text[index - 1];
	let current = text[index];
	if matches!(previous, '/' | '\\' | '_' | '-' | '.' | ' ' | ':') {
		return true;
	}
	// camelCase boundary
	previous.is_lowercase() && current.is_uppercase()
}

/// Filters and ranks a list of candidates, best first.
///
/// Ties keep the original order, so a stable input list produces a stable menu.
pub fn rank<'a, T, F>(query: &str, items: &'a [T], label: F) -> Vec<(usize, Match)>
where
	F: Fn(&'a T) -> &'a str,
{
	let mut scored: Vec<(usize, Match)> = items
		.iter()
		.enumerate()
		.filter_map(|(index, item)| fuzzy_match(query, label(item)).map(|found| (index, found)))
		.collect();
	scored.sort_by(|a, b| b.1.score.cmp(&a.1.score).then(a.0.cmp(&b.0)));
	scored
}

#[cfg(test)]
mod tests {
	use super::*;

	fn score(query: &str, candidate: &str) -> i32 {
		fuzzy_match(query, candidate).expect("expected a match").score
	}

	#[test]
	fn an_empty_query_matches_everything() {
		let found = fuzzy_match("", "anything").unwrap();
		assert_eq!(found.score, 0);
		assert!(found.indices.is_empty());
	}

	#[test]
	fn non_subsequences_do_not_match() {
		assert!(fuzzy_match("xyz", "abc").is_none());
		assert!(fuzzy_match("abcd", "abc").is_none());
		// Order matters.
		assert!(fuzzy_match("ba", "abc").is_none());
	}

	#[test]
	fn matching_is_case_insensitive_but_prefers_exact_case() {
		assert!(fuzzy_match("ABC", "abc").is_some());
		assert!(score("abc", "abc") > score("abc", "ABC"));
	}

	#[test]
	fn indices_point_at_the_matched_characters() {
		let found = fuzzy_match("mn", "main.rs").unwrap();
		assert_eq!(found.indices, vec![0, 3]);
	}

	#[test]
	fn consecutive_matches_beat_scattered_ones() {
		assert!(score("abc", "abcdef") > score("abc", "axbxcx"));
	}

	#[test]
	fn word_starts_are_rewarded() {
		assert!(score("fb", "foo_bar") > score("fb", "fabulous"));
		assert!(score("ce", "camelEdge") > score("ce", "cxxxxe"));
	}

	#[test]
	fn shorter_candidates_win_on_a_tie() {
		assert!(score("main", "main.rs") > score("main", "src/deep/nested/main.rs"));
	}

	#[test]
	fn path_separators_count_as_word_starts() {
		assert!(score("sm", "src/main.rs") > score("sm", "sxrxmx"));
	}

	#[test]
	fn ranking_orders_by_score_and_is_stable() {
		let items = ["settings.json", "src/main.rs", "main.rs"];
		let ranked = rank("main", &items, |item| *item);
		let names: Vec<&str> = ranked.iter().map(|(index, _)| items[*index]).collect();
		assert_eq!(names, vec!["main.rs", "src/main.rs"]);
	}

	#[test]
	fn ranking_drops_non_matches() {
		let items = ["alpha", "beta", "gamma"];
		let ranked = rank("zzz", &items, |item| *item);
		assert!(ranked.is_empty());
	}

	#[test]
	fn unicode_candidates_match_by_char() {
		let found = fuzzy_match("日本", "日本語のファイル").unwrap();
		assert_eq!(found.indices, vec![0, 1]);
	}
}
