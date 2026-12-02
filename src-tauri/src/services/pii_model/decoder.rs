//! Helpers for mapping model spans back to UTF-8 text. Kept independent of the
//! inference runtime so redaction accounting can be unit tested.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelSpan {
    pub start: usize,
    pub end: usize,
    pub label: String,
}

/// Convert character offsets from the tokenizer into byte offsets in `text`.
pub fn char_offsets_to_byte_offsets(text: &str, spans: &[ModelSpan]) -> Vec<ModelSpan> {
    let offsets: Vec<usize> = text
        .char_indices()
        .map(|(byte, _)| byte)
        .chain(std::iter::once(text.len()))
        .collect();
    spans
        .iter()
        .filter_map(|span| {
            let start = *offsets.get(span.start)?;
            let end = *offsets.get(span.end)?;
            (start < end).then_some(ModelSpan {
                start,
                end,
                label: span.label.clone(),
            })
        })
        .collect()
}

/// Drop overlapping spans, preferring the earlier and longer one.
pub fn merge_windows(spans: Vec<ModelSpan>) -> Vec<ModelSpan> {
    let mut sorted = spans;
    sorted.sort_by_key(|span| (span.start, std::cmp::Reverse(span.end)));
    let mut merged: Vec<ModelSpan> = Vec::new();
    for span in sorted {
        if let Some(last) = merged.last() {
            if span.start < last.end {
                continue;
            }
        }
        merged.push(span);
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_offsets_respect_utf8_boundaries() {
        let text = "aé中b";
        let spans = vec![ModelSpan {
            start: 1,
            end: 3,
            label: "EMAIL".into(),
        }];
        let converted = char_offsets_to_byte_offsets(text, &spans);
        assert_eq!(converted.len(), 1);
        assert_eq!(&text[converted[0].start..converted[0].end], "é中");
    }

    #[test]
    fn overlapping_spans_are_merged_deterministically() {
        let spans = vec![
            ModelSpan { start: 0, end: 5, label: "A".into() },
            ModelSpan { start: 3, end: 8, label: "B".into() },
            ModelSpan { start: 8, end: 10, label: "C".into() },
        ];
        let merged = merge_windows(spans);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].label, "A");
        assert_eq!(merged[1].label, "C");
    }
}
