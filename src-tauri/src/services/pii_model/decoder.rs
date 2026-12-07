//! Helpers for mapping model spans back to UTF-8 text. Kept independent of the
//! inference runtime so redaction accounting can be unit tested.

#[derive(Debug, Clone, PartialEq)]
pub struct ModelSpan {
    pub start: usize,
    pub end: usize,
    pub label: String,
    pub score: f32,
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
                score: span.score,
            })
        })
        .collect()
}

/// Decode flattened token logits. Offsets retain the tokenizer encoding's unit;
/// `Tokenizer::encode` uses bytes, unlike `encode_char_offsets`.
pub fn decode_window(
    logits: &[f32],
    token_count: usize,
    offsets: &[(usize, usize)],
    labels: &[String],
    threshold: f32,
) -> Vec<ModelSpan> {
    if labels.is_empty()
        || offsets.len() < token_count
        || !threshold.is_finite()
        || token_count.checked_mul(labels.len()) != Some(logits.len())
    {
        return Vec::new();
    }
    let mut spans = Vec::new();
    let mut current: Option<ModelSpan> = None;
    for (row, &(start, end)) in logits
        .chunks_exact(labels.len())
        .zip(offsets)
        .take(token_count)
    {
        if start >= end {
            continue;
        }
        if row.iter().any(|n| !n.is_finite()) {
            if let Some(span) = current.take() {
                spans.push(span);
            }
            continue;
        }
        let (best, &max) = row
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        let sum: f32 = row.iter().map(|value| (*value - max).exp()).sum();
        let probability = 1.0 / sum;
        let tag = &labels[best];
        let bio = tag
            .split_once('-')
            .filter(|(prefix, kind)| (*prefix == "B" || *prefix == "I") && !kind.is_empty());
        let Some((prefix, kind)) = bio else {
            if let Some(span) = current.take() {
                spans.push(span);
            }
            continue;
        };
        if prefix == "I"
            && current
                .as_ref()
                .is_some_and(|span| span.label == kind && span.end <= end)
        {
            let span = current.as_mut().unwrap();
            span.end = span.end.max(end);
            span.score = span.score.min(probability);
        } else {
            if let Some(span) = current.take() {
                spans.push(span);
            }
            current = Some(ModelSpan {
                start,
                end,
                label: kind.into(),
                score: probability,
            });
        }
    }
    if let Some(span) = current {
        spans.push(span);
    }
    spans
        .into_iter()
        .filter(|span| span.score.is_finite() && span.score >= threshold)
        .collect()
}

/// Collapse duplicate/window-cut detections before replacing text. Same-label
/// overlaps join so a window boundary cannot leave half an entity unmasked.
pub fn merge_windows(mut spans: Vec<ModelSpan>) -> Vec<ModelSpan> {
    spans.retain(|span| span.start < span.end && span.score.is_finite());
    spans.sort_by(|a, b| {
        a.start
            .cmp(&b.start)
            .then(b.end.cmp(&a.end))
            .then(b.score.total_cmp(&a.score))
    });
    let mut merged: Vec<ModelSpan> = Vec::new();
    for span in spans {
        if let Some(last) = merged.last_mut() {
            if span.start < last.end {
                if span.label == last.label {
                    last.end = last.end.max(span.end);
                    last.score = last.score.min(span.score);
                }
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
            score: 1.0,
        }];
        let converted = char_offsets_to_byte_offsets(text, &spans);
        assert_eq!(converted.len(), 1);
        assert_eq!(&text[converted[0].start..converted[0].end], "é中");
    }

    #[test]
    fn overlapping_spans_are_merged_deterministically() {
        let spans = vec![
            ModelSpan {
                start: 0,
                end: 5,
                label: "A".into(),
                score: 1.0,
            },
            ModelSpan {
                start: 3,
                end: 8,
                label: "B".into(),
                score: 1.0,
            },
            ModelSpan {
                start: 8,
                end: 10,
                label: "C".into(),
                score: 1.0,
            },
        ];
        let merged = merge_windows(spans);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].label, "A");
        assert_eq!(merged[1].label, "C");
    }
}

#[cfg(test)]
mod inference_regressions {
    use super::*;

    #[test]
    fn bio_logits_use_minimum_confidence_and_preserve_byte_offsets() {
        let labels = vec!["O".into(), "B-NAME".into(), "I-NAME".into()];
        let logits = [0., 10., 0., 0., 0., 10., 10., 0., 0.];
        let spans = decode_window(&logits, 3, &[(1, 4), (4, 7), (7, 11)], &labels, 0.8);
        assert_eq!(spans.len(), 1);
        assert_eq!((spans[0].start, spans[0].end), (1, 7));
        assert_eq!(spans[0].label, "NAME");
        assert!(spans[0].score > 0.99);
        let weak = [0., 10., 0., 0., 0., 1.];
        assert!(decode_window(&weak, 2, &[(0, 3), (3, 6)], &labels, 0.8).is_empty());
    }

    #[test]
    fn malformed_logits_and_special_tokens_do_not_produce_spans() {
        let labels = vec!["O".into(), "B-NAME".into()];
        assert!(decode_window(&[0., 10.], 1, &[(0, 0)], &labels, 0.5).is_empty());
        assert!(decode_window(&[0.], 1, &[(0, 3)], &labels, 0.5).is_empty());
        assert!(decode_window(&[f32::NAN, 10.], 1, &[(0, 3)], &labels, 0.5).is_empty());
    }
}
