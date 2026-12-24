use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use script_engine_api::{ExecutionObservation, ExecutionPhase, NativeErrorKind};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub raw: bool,
    pub only_strict: bool,
    pub no_strict: bool,
    pub module: bool,
    pub r#async: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Negative {
    pub phase: String,
    pub error_type: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Test262Meta {
    pub includes: Vec<String>,
    pub flags: Flags,
    pub negative: Option<Negative>,
    pub features: Vec<String>,
}

pub fn parse_meta(src: &str) -> Test262Meta {
    let Some(block) = frontmatter(src) else {
        return Test262Meta::default();
    };
    let mut meta = Test262Meta::default();
    let lines: Vec<&str> = block.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("includes:") {
            meta.includes = parse_list(rest, &lines, &mut i);
        } else if let Some(rest) = trimmed.strip_prefix("features:") {
            meta.features = parse_list(rest, &lines, &mut i);
        } else if let Some(rest) = trimmed.strip_prefix("flags:") {
            for flag in parse_list(rest, &lines, &mut i) {
                match flag.as_str() {
                    "raw" => meta.flags.raw = true,
                    "onlyStrict" => meta.flags.only_strict = true,
                    "noStrict" => meta.flags.no_strict = true,
                    "module" => meta.flags.module = true,
                    "async" => meta.flags.r#async = true,
                    _ => {},
                }
            }
        } else if trimmed.starts_with("negative:") {
            let base_indent = indent_of(line);
            let (mut phase, mut error_type) = (String::new(), String::new());
            while i + 1 < lines.len() && indent_of(lines[i + 1]) > base_indent {
                i += 1;
                let t = lines[i].trim();
                if let Some(v) = t.strip_prefix("phase:") {
                    phase = v.trim().to_string();
                } else if let Some(v) = t.strip_prefix("type:") {
                    error_type = v.trim().to_string();
                }
            }
            if !error_type.is_empty() {
                meta.negative = Some(Negative { phase, error_type });
            }
        }
        i += 1;
    }
    meta
}

fn frontmatter(src: &str) -> Option<&str> {
    let start = src.find("/*---")? + "/*---".len();
    let end = src[start..].find("---*/")? + start;
    Some(&src[start..end])
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn parse_list(rest: &str, lines: &[&str], i: &mut usize) -> Vec<String> {
    let rest = rest.trim();
    if rest.starts_with('[') {
        return rest
            .trim_matches(|c| c == '[' || c == ']')
            .split(',')
            .map(|s| s.trim().trim_matches(['"', '\'']).to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    let base = indent_of(lines[*i]);
    let mut out = Vec::new();
    while *i + 1 < lines.len() {
        let next = lines[*i + 1];
        if indent_of(next) <= base {
            break;
        }
        let t = next.trim();
        if let Some(item) = t.strip_prefix("- ") {
            out.push(item.trim().trim_matches(['"', '\'']).to_string());
            *i += 1;
        } else {
            break;
        }
    }
    out
}

pub struct Harness {
    dir: PathBuf,
    assert_js: String,
    sta_js: String,
}

impl Harness {
    pub fn load(harness_dir: &Path) -> io::Result<Harness> {
        Ok(Harness {
            dir: harness_dir.to_path_buf(),
            assert_js: fs::read_to_string(harness_dir.join("assert.js"))?,
            sta_js: fs::read_to_string(harness_dir.join("sta.js"))?,
        })
    }

    fn include(&self, name: &str) -> io::Result<String> {
        fs::read_to_string(self.dir.join(name))
    }

    pub fn assemble(&self, test_src: &str, meta: &Test262Meta, strict: bool) -> io::Result<String> {
        if meta.flags.raw {
            return Ok(test_src.to_string());
        }
        let mut out = String::new();
        if strict {
            out.push_str("\"use strict\";\n");
        }
        out.push_str(&self.assert_js);
        out.push('\n');
        out.push_str(&self.sta_js);
        out.push('\n');
        if meta.flags.r#async {
            out.push_str(&self.include("doneprintHandle.js")?);
            out.push('\n');
        }
        for inc in &meta.includes {
            out.push_str(&self.include(inc)?);
            out.push('\n');
        }
        out.push_str(test_src);
        Ok(out)
    }

    pub fn preamble(&self, meta: &Test262Meta) -> io::Result<String> {
        if meta.flags.raw {
            return Ok(String::new());
        }
        let mut out = String::new();
        out.push_str(&self.assert_js);
        out.push('\n');
        out.push_str(&self.sta_js);
        out.push('\n');
        if meta.flags.r#async {
            out.push_str(&self.include("doneprintHandle.js")?);
            out.push('\n');
        }
        for inc in &meta.includes {
            out.push_str(&self.include(inc)?);
            out.push('\n');
        }
        Ok(out)
    }
}

pub fn strict_variants(flags: &Flags) -> Vec<bool> {
    if flags.raw || flags.module {
        return vec![false];
    }
    match (flags.only_strict, flags.no_strict) {
        (true, _) => vec![true],
        (_, true) => vec![false],
        _ => vec![false, true],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyRoute {
    Script { strict: bool, completion: bool },
    Module { completion: bool },
}

pub fn body_routes(flags: &Flags) -> Vec<BodyRoute> {
    if flags.module {
        return vec![BodyRoute::Module {
            completion: flags.r#async,
        }];
    }
    strict_variants(flags)
        .into_iter()
        .map(|strict| BodyRoute::Script {
            strict,
            completion: flags.r#async,
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Observation {
    Completed,
    Execution(ExecutionObservation),
    HarnessError { phase: ExecutionPhase },
    CompletionFailure,
    Incomplete,
    SetupError,
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Pass,
    Fail,
    Unsupported,
    Error,
}

pub fn classify(negative: Option<&Negative>, observation: &Observation) -> Outcome {
    match observation {
        Observation::SetupError => Outcome::Error,
        Observation::Unsupported => Outcome::Unsupported,
        Observation::Completed => {
            if negative.is_none() {
                Outcome::Pass
            } else {
                Outcome::Fail
            }
        },
        Observation::Execution(ExecutionObservation::Completed) => {
            if negative.is_some() { Outcome::Fail } else { Outcome::Pass }
        },
        Observation::HarnessError { phase } => {
            let Some(negative) = negative else { return Outcome::Fail; };
            if negative.error_type == "Test262Error" &&
                ((negative.phase == "parse" && *phase == ExecutionPhase::Parse) ||
                 (negative.phase == "resolution" && *phase == ExecutionPhase::Resolution) ||
                 (negative.phase == "runtime" && *phase == ExecutionPhase::Runtime)) {
                Outcome::Pass
            } else {
                Outcome::Fail
            }
        },
        Observation::Execution(ExecutionObservation::Failed { phase, native_error }) => {
            let Some(negative) = negative else { return Outcome::Fail; };
            let expected_phase = match negative.phase.as_str() {
                "parse" => ExecutionPhase::Parse,
                "resolution" => ExecutionPhase::Resolution,
                "runtime" => ExecutionPhase::Runtime,
                _ => return Outcome::Error,
            };
            let phase = match (phase, native_error) {
                (ExecutionPhase::Load, Some(NativeErrorKind::SyntaxError)) => {
                    ExecutionPhase::Resolution
                },
                (ExecutionPhase::Load, _) => return Outcome::Unsupported,
                (phase, _) => *phase,
            };
            if phase != expected_phase {
                return Outcome::Fail;
            }
            match native_error {
                Some(actual) if actual.name() == negative.error_type => Outcome::Pass,
                Some(_) => Outcome::Fail,
                None => Outcome::Fail,
            }
        },
        Observation::Execution(ExecutionObservation::Pending | ExecutionObservation::Unsupported) => {
            Outcome::Unsupported
        },
        Observation::CompletionFailure => Outcome::Fail,
        Observation::Incomplete => Outcome::Fail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_module_async_as_one_module_body_with_completion() {
        let flags = Flags {
            module: true,
            r#async: true,
            ..Flags::default()
        };
        assert_eq!(
            body_routes(&flags),
            vec![BodyRoute::Module { completion: true }]
        );
    }

    #[test]
    fn route_script_strict_variants_and_raw_source() {
        assert_eq!(
            body_routes(&Flags::default()),
            vec![
                BodyRoute::Script {
                    strict: false,
                    completion: false
                },
                BodyRoute::Script {
                    strict: true,
                    completion: false
                },
            ]
        );
        assert_eq!(
            body_routes(&Flags {
                raw: true,
                ..Flags::default()
            }),
            vec![BodyRoute::Script {
                strict: false,
                completion: false
            },]
        );
    }

    #[test]
    fn negative_body_errors_require_exact_phase_and_native_brand() {
        let negative = Negative {
            phase: "parse".into(),
            error_type: "SyntaxError".into(),
        };
        assert_eq!(
            classify(Some(&negative), &Observation::Execution(ExecutionObservation::Failed {
                phase: ExecutionPhase::Parse,
                native_error: Some(script_engine_api::NativeErrorKind::SyntaxError),
            })),
            Outcome::Pass
        );
        assert_eq!(classify(Some(&negative), &Observation::Execution(ExecutionObservation::Failed {
            phase: ExecutionPhase::Runtime,
            native_error: Some(script_engine_api::NativeErrorKind::SyntaxError),
        })), Outcome::Fail);
        assert_eq!(classify(Some(&negative), &Observation::Execution(ExecutionObservation::Failed {
            phase: ExecutionPhase::Parse,
            native_error: Some(script_engine_api::NativeErrorKind::TypeError),
        })), Outcome::Fail);
        assert_eq!(classify(Some(&negative), &Observation::Execution(ExecutionObservation::Failed {
            phase: ExecutionPhase::Parse,
            native_error: None,
        })), Outcome::Fail);
    }

    #[test]
    fn a_syntax_error_in_a_dependency_belongs_to_the_resolution_phase() {
        let load = |error| {
            Observation::Execution(ExecutionObservation::Failed {
                phase: ExecutionPhase::Load,
                native_error: Some(error),
            })
        };
        let expected = |phase: &str| Negative {
            phase: phase.into(),
            error_type: "SyntaxError".into(),
        };
        let syntax_error = load(NativeErrorKind::SyntaxError);
        assert_eq!(
            classify(Some(&expected("resolution")), &syntax_error),
            Outcome::Pass
        );
        assert_eq!(
            classify(Some(&expected("parse")), &syntax_error),
            Outcome::Fail
        );
        assert_eq!(
            classify(
                Some(&expected("resolution")),
                &load(NativeErrorKind::TypeError)
            ),
            Outcome::Unsupported
        );
    }

    #[test]
    fn setup_and_completion_failures_never_satisfy_negative() {
        let negative = Negative {
            phase: "runtime".into(),
            error_type: "TypeError".into(),
        };
        assert_eq!(
            classify(Some(&negative), &Observation::SetupError),
            Outcome::Error
        );
        assert_eq!(
            classify(Some(&negative), &Observation::Incomplete),
            Outcome::Fail
        );
        assert_eq!(
            classify(Some(&negative), &Observation::CompletionFailure),
            Outcome::Fail
        );
        assert_eq!(
            classify(Some(&negative), &Observation::Completed),
            Outcome::Fail
        );
        assert_eq!(
            classify(Some(&negative), &Observation::Unsupported),
            Outcome::Unsupported
        );
    }

    #[test]
    fn parses_includes_and_features() {
        let src = "/*---\nesid: sec-array.prototype.at\ndescription: >\n  multi\n  line\nincludes: [resizableArrayBufferUtils.js]\nfeatures: [resizable-arraybuffer]\n---*/\nvar x = 1;";
        let m = parse_meta(src);
        assert_eq!(m.includes, vec!["resizableArrayBufferUtils.js"]);
        assert_eq!(m.features, vec!["resizable-arraybuffer"]);
        assert!(m.negative.is_none());
        assert_eq!(
            strict_variants(&m.flags),
            vec![false, true],
            "no flag -> both modes"
        );
    }

    #[test]
    fn parses_negative_and_only_strict() {
        let src = "/*---\nes5id: 10.5-1gs\nnegative:\n  phase: parse\n  type: SyntaxError\nflags: [onlyStrict]\n---*/\nwith({}){}";
        let m = parse_meta(src);
        assert_eq!(
            m.negative,
            Some(Negative {
                phase: "parse".into(),
                error_type: "SyntaxError".into()
            })
        );
        assert!(m.flags.only_strict);
        assert_eq!(strict_variants(&m.flags), vec![true]);
    }

    #[test]
    fn raw_runs_once_unwrapped() {
        let src = "/*---\nflags: [raw]\n---*/\nthrow 0;";
        let m = parse_meta(src);
        assert!(m.flags.raw);
        assert_eq!(strict_variants(&m.flags), vec![false]);
    }

    #[test]
    fn no_frontmatter_is_default() {
        let m = parse_meta("var x = 1;");
        assert_eq!(m, Test262Meta::default());
    }

    #[test]
    fn assemble_wraps_strict_and_skips_for_raw() {
        let dir = std::env::temp_dir().join("genet-test262-asm");
        let _ = fs::create_dir_all(&dir);
        fs::write(dir.join("assert.js"), "/*assert*/").unwrap();
        fs::write(dir.join("sta.js"), "/*sta*/").unwrap();
        let h = Harness::load(&dir).unwrap();

        let meta = parse_meta("/*---\n---*/\ncode;");
        let strict = h.assemble("code;", &meta, true).unwrap();
        assert!(strict.starts_with("\"use strict\";\n"));
        assert!(
            strict.contains("/*assert*/")
                && strict.contains("/*sta*/")
                && strict.ends_with("code;")
        );

        let raw_meta = parse_meta("/*---\nflags: [raw]\n---*/\ncode;");
        assert_eq!(h.assemble("code;", &raw_meta, false).unwrap(), "code;");
        assert_eq!(h.preamble(&raw_meta).unwrap(), "");
    }

    #[test]
    #[ignore = "reads a real test262 file"]
    fn real_test262_parses() {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/wpt/tests/third_party/test262/test/language/types/boolean");
        let file = fs::read_dir(&p)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "js"))
            .expect("a boolean test");
        let src = fs::read_to_string(&file).unwrap();
        let _ = parse_meta(&src);
        let harness = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/wpt/tests/third_party/test262/harness");
        assert!(Harness::load(&harness).is_ok(), "harness loads");
    }
}
