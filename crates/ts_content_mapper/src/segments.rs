//! Span maps: the `mappings` of a transform result, and a checker that enforces what tsrs
//! enforces on them (`tsrs_spanmap::SpanMap::validate`, plus the host's code-point check in
//! `hostimpl.rs` `PositionNormalizer::normalize`), so a bad map fails our tests instead of
//! spending tsrs's failure budget.
//!
//! Offsets here are UTF-8 bytes (the checker validates a UTF-8 mapper's output).

use std::fmt;

use serde::ser::{Serialize, SerializeTuple, Serializer};

use crate::protocol::{TransformResult, VIRTUAL_EXTENSIONS};

/// How a segment's virtual span relates to its original span (`tsrs_spanmap::Kind`).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Kind {
    /// Same length, same bytes; positions map 1:1.
    Verbatim = 0,
    /// The whole virtual span maps to the whole original span; interior positions clamp.
    Atom = 1,
    /// Atom geometry, and both texts name the same entity.
    Alias = 2,
}

/// Language-service features a segment opts into (`tsrs_spanmap::Feature`). Diagnostics always
/// map and cannot opt out; text edits also need verbatim geometry.
pub mod feature {
    pub const HOVER: u32 = 1 << 0;
    pub const SIGNATURE_HELP: u32 = 1 << 1;
    pub const COMPLETION: u32 = 1 << 2;
    pub const DEFINITION: u32 = 1 << 3;
    pub const TYPE_DEFINITION: u32 = 1 << 4;
    pub const IMPLEMENTATION: u32 = 1 << 5;
    pub const REFERENCES: u32 = 1 << 6;
    pub const DOCUMENT_HIGHLIGHTS: u32 = 1 << 7;
    pub const RENAME: u32 = 1 << 8;
    pub const CALL_HIERARCHY: u32 = 1 << 9;
    pub const NONE: u32 = 0;
    /// Every feature tsrs v0.19.0 knows (20 bits).
    pub const ALL: u32 = (1 << 20) - 1;
}

/// `[virtualStart, virtualLength, originalStart, originalLength, kind, features?]`; a 5-tuple
/// means all features.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Segment {
    pub virtual_start: u32,
    pub virtual_length: u32,
    pub original_start: u32,
    pub original_length: u32,
    pub kind: Kind,
    /// `None` serializes a 5-tuple (all features).
    pub features: Option<u32>,
}

impl Segment {
    /// An equal-text run with all features.
    pub fn verbatim(virtual_start: u32, original_start: u32, length: u32) -> Self {
        Self {
            virtual_start,
            virtual_length: length,
            original_start,
            original_length: length,
            kind: Kind::Verbatim,
            features: None,
        }
    }

    pub fn virtual_end(&self) -> u32 {
        self.virtual_start + self.virtual_length
    }

    pub fn original_end(&self) -> u32 {
        self.original_start + self.original_length
    }
}

impl Serialize for Segment {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let len = if self.features.is_some() { 6 } else { 5 };
        let mut tuple = serializer.serialize_tuple(len)?;
        tuple.serialize_element(&self.virtual_start)?;
        tuple.serialize_element(&self.virtual_length)?;
        tuple.serialize_element(&self.original_start)?;
        tuple.serialize_element(&self.original_length)?;
        tuple.serialize_element(&(self.kind as u32))?;
        if let Some(features) = self.features {
            tuple.serialize_element(&features)?;
        }
        tuple.end()
    }
}

/// Why a span map (or a transform result) would be rejected.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SegmentError {
    /// Starts before the previous segment ends, or runs past the virtual text (tsrs: overlap).
    Overlap { index: usize, virtual_start: u32 },
    /// The original span runs past the original text.
    OutOfBounds { index: usize, original_end: u32 },
    /// A verbatim segment whose lengths or bytes differ.
    VerbatimMismatch {
        index: usize,
        virtual_start: u32,
        original_start: u32,
    },
    /// Feature bits tsrs does not know.
    Feature { index: usize, features: u32 },
    /// An offset inside a UTF-8 sequence (tsrs: "splits a Unicode code point").
    SplitsCodePoint {
        index: usize,
        side: Side,
        offset: u32,
    },
    /// The extension is not one tsrs allows for a virtual file.
    Extension(String),
    /// A mapper diagnostic out of the original text or splitting a code point.
    Diagnostic {
        index: usize,
        start: u32,
        length: u32,
    },
}

/// Which text an offset is in.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Side {
    Virtual,
    Original,
}

impl fmt::Display for SegmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Overlap {
                index,
                virtual_start,
            } => write!(
                f,
                "segment {index} at virtual {virtual_start} overlaps the previous one or runs past the virtual text"
            ),
            Self::OutOfBounds {
                index,
                original_end,
            } => write!(
                f,
                "segment {index} ends at original {original_end}, past the original text"
            ),
            Self::VerbatimMismatch {
                index,
                virtual_start,
                original_start,
            } => write!(
                f,
                "verbatim segment {index} (virtual {virtual_start}, original {original_start}) is not the same text on both sides"
            ),
            Self::Feature { index, features } => {
                write!(f, "segment {index} has unknown feature bits {features:#x}")
            }
            Self::SplitsCodePoint {
                index,
                side,
                offset,
            } => write!(
                f,
                "segment {index} splits a code point at {side:?} offset {offset}"
            ),
            Self::Extension(extension) => write!(f, "unsupported virtual extension {extension:?}"),
            Self::Diagnostic {
                index,
                start,
                length,
            } => write!(
                f,
                "mapper diagnostic {index} [{start}, +{length}) is out of bounds or splits a code point"
            ),
        }
    }
}

impl std::error::Error for SegmentError {}

fn on_boundary(text: &str, offset: u32) -> bool {
    text.is_char_boundary(offset as usize)
}

/// Checks `segments` against the virtual and original texts as tsrs does: ordered and disjoint
/// in virtual space and inside the virtual text, original spans inside the original text (they
/// may overlap and run out of order), verbatim segments byte-equal with equal lengths, known
/// features, and every offset on a code-point boundary. Gaps are fine; an empty map is valid.
pub fn validate(
    segments: &[Segment],
    virtual_text: &str,
    original: &str,
) -> Result<(), SegmentError> {
    let virtual_len = virtual_text.len() as u64;
    let original_len = original.len() as u64;
    let mut previous_end = 0u64;
    for (index, segment) in segments.iter().enumerate() {
        let virtual_start = u64::from(segment.virtual_start);
        let virtual_end = virtual_start + u64::from(segment.virtual_length);
        if virtual_start < previous_end || virtual_end > virtual_len {
            return Err(SegmentError::Overlap {
                index,
                virtual_start: segment.virtual_start,
            });
        }
        previous_end = virtual_end;
        let original_end = u64::from(segment.original_start) + u64::from(segment.original_length);
        if original_end > original_len {
            return Err(SegmentError::OutOfBounds {
                index,
                original_end: original_end as u32,
            });
        }
        for (side, text, offset) in [
            (Side::Virtual, virtual_text, segment.virtual_start),
            (Side::Virtual, virtual_text, segment.virtual_end()),
            (Side::Original, original, segment.original_start),
            (Side::Original, original, segment.original_end()),
        ] {
            if !on_boundary(text, offset) {
                return Err(SegmentError::SplitsCodePoint {
                    index,
                    side,
                    offset,
                });
            }
        }
        if segment.kind == Kind::Verbatim
            && (segment.virtual_length != segment.original_length
                || virtual_text.as_bytes()[segment.virtual_start as usize..virtual_end as usize]
                    != original.as_bytes()[segment.original_start as usize..original_end as usize])
        {
            return Err(SegmentError::VerbatimMismatch {
                index,
                virtual_start: segment.virtual_start,
                original_start: segment.original_start,
            });
        }
        if let Some(features) = segment.features
            && features & !feature::ALL != 0
        {
            return Err(SegmentError::Feature { index, features });
        }
    }
    Ok(())
}

/// [`validate`] plus the rest of what tsrs checks on a UTF-8 transform result: the extension,
/// and mapper diagnostics inside the original text on code-point boundaries.
pub fn validate_result(result: &TransformResult, original: &str) -> Result<(), SegmentError> {
    if !VIRTUAL_EXTENSIONS.contains(&result.extension.as_str()) {
        return Err(SegmentError::Extension(result.extension.clone()));
    }
    validate(&result.mappings, &result.text, original)?;
    for (index, diagnostic) in result.diagnostics.iter().enumerate() {
        let end = u64::from(diagnostic.start) + u64::from(diagnostic.length);
        if end > original.len() as u64
            || !on_boundary(original, diagnostic.start)
            || !on_boundary(original, end as u32)
        {
            return Err(SegmentError::Diagnostic {
                index,
                start: diagnostic.start,
                length: diagnostic.length,
            });
        }
    }
    Ok(())
}

/// What [`verbatim_segments`] left out, counted rather than silent.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Dropped {
    /// Runs that overlap an earlier (longer or earlier-starting) run in virtual space.
    pub overlapping: usize,
    /// Runs whose two sides are not the same text, out of bounds, or not on code-point
    /// boundaries.
    pub not_verbatim: usize,
}

/// Turns equal-text runs `(virtual_start, original_start, length)` into a valid verbatim span
/// map: drops empty runs and runs that are not the same text on both sides, sorts by virtual
/// start (longest first on ties), keeps the first of overlapping runs, and merges runs adjacent
/// on both sides.
pub fn verbatim_segments(
    runs: impl IntoIterator<Item = (u32, u32, u32)>,
    virtual_text: &str,
    original: &str,
) -> (Vec<Segment>, Dropped) {
    let mut dropped = Dropped::default();
    let mut candidates: Vec<(u32, u32, u32)> = runs
        .into_iter()
        .filter(|&(_, _, length)| length > 0)
        .filter(|&(virtual_start, original_start, length)| {
            let equal = matches!(
                (
                    virtual_text.get(virtual_start as usize..(virtual_start + length) as usize),
                    original.get(original_start as usize..(original_start + length) as usize),
                ),
                (Some(left), Some(right)) if left == right
            );
            if !equal {
                dropped.not_verbatim += 1;
            }
            equal
        })
        .collect();
    candidates.sort_by(|a, b| a.0.cmp(&b.0).then(b.2.cmp(&a.2)));
    let mut segments: Vec<Segment> = Vec::with_capacity(candidates.len());
    for (virtual_start, original_start, length) in candidates {
        if let Some(last) = segments.last_mut() {
            if virtual_start < last.virtual_end() {
                dropped.overlapping += 1;
                continue;
            }
            if virtual_start == last.virtual_end() && original_start == last.original_end() {
                last.virtual_length += length;
                last.original_length += length;
                continue;
            }
        }
        segments.push(Segment::verbatim(virtual_start, original_start, length));
    }
    (segments, dropped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::MapperDiagnostic;

    fn atom(
        virtual_start: u32,
        virtual_length: u32,
        original_start: u32,
        original_length: u32,
    ) -> Segment {
        Segment {
            virtual_start,
            virtual_length,
            original_start,
            original_length,
            kind: Kind::Atom,
            features: Some(feature::NONE),
        }
    }

    #[test]
    fn serializes_five_and_six_tuples() {
        let json = serde_json::to_string(&[Segment::verbatim(1, 2, 3), atom(4, 5, 6, 7)]).unwrap();
        assert_eq!(json, "[[1,3,2,3,0],[4,5,6,7,1,0]]");
    }

    #[test]
    fn accepts_gaps_and_out_of_order_originals() {
        // virtual: "// h\nfoo bar", original: "bar foo"
        let virtual_text = "// h\nfoo bar";
        let original = "bar foo";
        let segments = [
            Segment::verbatim(5, 4, 3),
            Segment::verbatim(9, 0, 3),
            // An original range mapped twice is allowed.
            atom(8, 1, 0, 7),
        ];
        assert_eq!(validate(&segments[..2], virtual_text, original), Ok(()));
        assert!(validate(&[], virtual_text, original).is_ok());
        let mut twice = vec![segments[0], segments[2], segments[1]];
        assert_eq!(validate(&twice, virtual_text, original), Ok(()));
        twice.swap(0, 1);
        assert!(matches!(
            validate(&twice, virtual_text, original),
            Err(SegmentError::Overlap { index: 1, .. })
        ));
    }

    #[test]
    fn rejects_what_tsrs_rejects() {
        let original = "abc é";
        let virtual_text = "xabc é";
        assert!(validate(&[Segment::verbatim(1, 0, 6)], virtual_text, original).is_ok());
        // Overlap in virtual space.
        assert!(matches!(
            validate(
                &[Segment::verbatim(1, 0, 2), Segment::verbatim(2, 1, 2)],
                virtual_text,
                original
            ),
            Err(SegmentError::Overlap { index: 1, .. })
        ));
        // Past the virtual text.
        assert!(matches!(
            validate(&[atom(5, 9, 0, 1)], virtual_text, original),
            Err(SegmentError::Overlap { index: 0, .. })
        ));
        // Past the original text.
        assert!(matches!(
            validate(&[atom(0, 1, 4, 9)], virtual_text, original),
            Err(SegmentError::OutOfBounds { .. })
        ));
        // Verbatim bytes differ, or lengths differ.
        assert!(matches!(
            validate(&[Segment::verbatim(0, 0, 3)], virtual_text, original),
            Err(SegmentError::VerbatimMismatch { .. })
        ));
        let mut uneven = Segment::verbatim(1, 0, 3);
        uneven.original_length = 2;
        assert!(matches!(
            validate(&[uneven], virtual_text, original),
            Err(SegmentError::VerbatimMismatch { .. })
        ));
        // Splits `é` (2 bytes at original 4, virtual 5).
        assert!(matches!(
            validate(&[atom(0, 1, 5, 1)], virtual_text, original),
            Err(SegmentError::SplitsCodePoint {
                side: Side::Original,
                ..
            })
        ));
        assert!(matches!(
            validate(&[atom(6, 1, 0, 1)], virtual_text, original),
            Err(SegmentError::SplitsCodePoint {
                side: Side::Virtual,
                ..
            })
        ));
        // Unknown feature bits.
        let mut features = atom(0, 1, 0, 1);
        features.features = Some(1 << 20);
        assert!(matches!(
            validate(&[features], virtual_text, original),
            Err(SegmentError::Feature { .. })
        ));
    }

    #[test]
    fn checks_results() {
        let original = "aé";
        let mut result = TransformResult {
            text: "export {};\n".into(),
            extension: ".tsx".into(),
            mappings: vec![],
            diagnostics: vec![MapperDiagnostic {
                message_text: "x".into(),
                start: 1,
                length: 2,
                code: 1,
            }],
        };
        assert_eq!(validate_result(&result, original), Ok(()));
        result.diagnostics[0].length = 1;
        assert!(matches!(
            validate_result(&result, original),
            Err(SegmentError::Diagnostic { .. })
        ));
        result.diagnostics.clear();
        result.extension = ".tsrx".into();
        assert!(matches!(
            validate_result(&result, original),
            Err(SegmentError::Extension(_))
        ));
    }

    #[test]
    fn builds_verbatim_segments() {
        let original = "let a = 1; let b = 2;";
        let virtual_text = "/*h*/let a = 1; let b = 2;";
        let runs = [
            (5 + 11, 11, 10), // "let b = 2;"
            (5, 0, 4),        // "let "
            (9, 4, 6),        // "a = 1;" adjacent on both sides: merged
            (6, 1, 2),        // nested inside the first run: dropped
            (0, 0, 3),        // "/*h" vs "let": not verbatim
            (3, 3, 0),        // empty: ignored
        ];
        let (segments, dropped) = verbatim_segments(runs, virtual_text, original);
        assert_eq!(
            segments,
            vec![Segment::verbatim(5, 0, 10), Segment::verbatim(16, 11, 10)]
        );
        assert_eq!(
            dropped,
            Dropped {
                overlapping: 1,
                not_verbatim: 1
            }
        );
        assert_eq!(validate(&segments, virtual_text, original), Ok(()));
    }
}
