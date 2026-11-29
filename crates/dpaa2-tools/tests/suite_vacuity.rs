//! The board-wide sitting-vacuity lint (portal-evidence-hardening, bead
//! dpaa2-controlplane-ova.3; models/board/README.md "Sitting vacuity"). It discovers every
//! preflighted suite by convention, with no per-suite registration: a suite is any
//! `models/board/*/*.sh`, and it carries a preflight when a `crates/*/tests/*.rs` file
//! declares a module-level `const PREFLIGHT_GREPS` and embeds that suite through
//! `include_str!`. Each discovered suite is judged against that file's own `PREFLIGHT_GREPS`
//! and `LIVE_ONLY`, read back from the source text, and the set of suites read is pinned in
//! [`REACH`], so a suite dropping out of reach is itself a refusal.

mod vacuity;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The lint's recorded reach, by suite name. A preflighted suite landing or leaving moves the
/// discovered set; this pin is then bumped deliberately, never silently.
const REACH: [&str; 1] = ["V-ROLLBACK-1"];

/// The repository root.
fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root resolves")
}

/// The files matching `dir/*/<below>/*<ext>`, canonicalized and sorted.
fn glob2(dir: &Path, ext: &str, below: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for sub in std::fs::read_dir(dir)
        .expect("read the glob root")
        .flatten()
    {
        let Ok(files) = std::fs::read_dir(sub.path().join(below)) else {
            continue;
        };
        for f in files.flatten() {
            let path = f.path();
            if path.is_file() && path.to_string_lossy().ends_with(ext) {
                out.push(path.canonicalize().expect("a globbed path resolves"));
            }
        }
    }
    out.sort();
    out
}

/// A Rust token of the const subset the preflight arrays use.
#[derive(Debug, PartialEq)]
enum Tok {
    Num(u32),
    Str(String),
    Ident(String),
    Punct(char),
}

/// Lexes one token off the front of `s`, skipping whitespace and line comments. Any form
/// outside the subset (a macro, a byte string, an unknown escape) panics, so a preflight that
/// outgrows the reader fails loudly instead of reading as empty.
fn lex(s: &mut &str) -> Tok {
    loop {
        *s = s.trim_start();
        match s.strip_prefix("//") {
            Some(rest) => *s = rest.split_once('\n').map_or("", |(_, r)| r),
            None => break,
        }
    }
    let c = s
        .chars()
        .next()
        .expect("a token before the end of the source");
    if c == '"' {
        let mut out = String::new();
        let mut chars = s[1..].char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => {
                    *s = &s[i + 2..];
                    return Tok::Str(out);
                }
                '\\' => match chars.next().map(|(_, e)| e) {
                    Some('\\') => out.push('\\'),
                    Some('"') => out.push('"'),
                    Some('\'') => out.push('\''),
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('\n') => {
                        while chars.clone().next().is_some_and(|(_, c)| c.is_whitespace()) {
                            chars.next();
                        }
                    }
                    e => panic!("unsupported escape {e:?} in a preflight string"),
                },
                c => out.push(c),
            }
        }
        panic!("an unclosed preflight string");
    }
    if let Some(raw) = s.strip_prefix('r').filter(|r| r.starts_with(['"', '#'])) {
        let hashes = raw.len() - raw.trim_start_matches('#').len();
        let body = raw[hashes..]
            .strip_prefix('"')
            .expect("a raw string opens with a quote");
        let close = format!("\"{}", "#".repeat(hashes));
        let end = body.find(&close).expect("a closed raw string");
        let out = body[..end].to_owned();
        *s = &body[end + close.len()..];
        return Tok::Str(out);
    }
    let word = s
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(s.len());
    if word == 0 {
        assert!(
            "()[],;=:&".contains(c),
            "unsupported {c:?} in a preflight const"
        );
        *s = &s[c.len_utf8()..];
        return Tok::Punct(c);
    }
    let (w, rest) = s.split_at(word);
    *s = rest;
    match w.parse() {
        Ok(n) => Tok::Num(n),
        Err(_) => Tok::Ident(w.to_owned()),
    }
}

/// The text after the `=` of the module-level `const <name>` in `src`, if declared.
fn const_rhs<'a>(src: &'a str, name: &str) -> Option<&'a str> {
    let at = src
        .match_indices(&format!("const {name}"))
        .find(|(i, m)| {
            (*i == 0 || src[..*i].ends_with('\n')) && src[i + m.len()..].starts_with([':', ' '])
        })?
        .0;
    let rhs = &src[at..];
    Some(&rhs[rhs.find('=').expect("a const initializer") + 1..])
}

/// The `(step, grep)` pairs of the array const `name` in `src`: the first two fields of each
/// tuple, a grep given inline or as a named `&str` const of the same file.
fn array_greps(src: &str, name: &str) -> Vec<(u32, String)> {
    let Some(mut s) = const_rhs(src, name) else {
        return Vec::new();
    };
    assert_eq!(lex(&mut s), Tok::Punct('['), "{name} is an array literal");
    let mut out = Vec::new();
    loop {
        match lex(&mut s) {
            Tok::Punct(']') => return out,
            Tok::Punct(',') => {}
            Tok::Punct('(') => {
                let mut fields = Vec::new();
                loop {
                    match lex(&mut s) {
                        Tok::Punct(')') => break,
                        Tok::Punct(',') => {}
                        t => fields.push(t),
                    }
                }
                let step = match fields.first() {
                    Some(Tok::Num(n)) => *n,
                    f => panic!("{name}: a step number, not {f:?}"),
                };
                let grep = match fields.get(1) {
                    Some(Tok::Str(g)) => g.clone(),
                    Some(Tok::Ident(id)) => {
                        let mut rhs = const_rhs(src, id)
                            .unwrap_or_else(|| panic!("{name}: {id} is a const of the file"));
                        match lex(&mut rhs) {
                            Tok::Str(g) => g,
                            t => panic!("{name}: {id} is a string literal, not {t:?}"),
                        }
                    }
                    f => panic!("{name}: a grep, not {f:?}"),
                };
                out.push((step, grep));
            }
            t => panic!("{name}: unexpected {t:?}"),
        }
    }
}

/// One suite's refusals, each prefixed with the suite name: its step greps against the
/// preflight file's own `PREFLIGHT_GREPS` and `LIVE_ONLY`.
fn suite_refusals(suite_name: &str, suite: &str, preflight_src: &str) -> Vec<String> {
    fn borrow(v: &[(u32, String)]) -> Vec<(u32, &str)> {
        v.iter().map(|(s, p)| (*s, p.as_str())).collect()
    }
    let preflight = array_greps(preflight_src, "PREFLIGHT_GREPS");
    let live_only = array_greps(preflight_src, "LIVE_ONLY");
    vacuity::refusals(suite, &borrow(&preflight), &borrow(&live_only))
        .into_iter()
        .map(|r| format!("{suite_name}: {r}"))
        .collect()
}

/// Discovers the preflighted suites under `repo` and lints each: the reach (suite name to the
/// preflight file that carries it) and every refusal, discovery refusals included.
fn lint(repo: &Path) -> (BTreeMap<String, PathBuf>, Vec<String>) {
    let suites = glob2(&repo.join("models/board"), ".sh", "");
    let mut reach = BTreeMap::new();
    let mut refusals = Vec::new();
    for test in glob2(&repo.join("crates"), ".rs", "tests") {
        let src = std::fs::read_to_string(&test).expect("read a test file");
        if const_rhs(&src, "PREFLIGHT_GREPS").is_none() {
            continue;
        }
        let dir = test.parent().expect("a test file has a directory");
        let embedded: Vec<PathBuf> = src
            .split("include_str!(\"")
            .skip(1)
            .filter_map(|tail| tail.split('"').next())
            .filter_map(|target| dir.join(target).canonicalize().ok())
            .filter(|path| suites.contains(path))
            .collect();
        let shown = test
            .strip_prefix(repo)
            .unwrap_or(&test)
            .display()
            .to_string();
        let [suite] = embedded.as_slice() else {
            refusals.push(format!(
                "{shown}: declares PREFLIGHT_GREPS but embeds {} board suites, not exactly one",
                embedded.len()
            ));
            continue;
        };
        let name = suite
            .parent()
            .and_then(Path::file_name)
            .expect("a suite lives in its own directory")
            .to_string_lossy()
            .into_owned();
        let text = std::fs::read_to_string(suite).expect("read the suite");
        refusals.extend(suite_refusals(&name, &text, &src));
        if let Some(prior) = reach.insert(name.clone(), test.clone()) {
            refusals.push(format!(
                "{name}: preflighted twice ({} and {shown})",
                prior.display()
            ));
        }
    }
    (reach, refusals)
}

fn assert_no_refusals(refusals: &[String]) {
    assert!(
        refusals.is_empty(),
        "the vacuity lint refused:\n{}",
        refusals.join("\n")
    );
}

/// Every preflighted suite passes the vacuity lint (mbt-harness requirement), and the set read
/// is exactly [`REACH`]: a suite silently dropping out of reach fails here by name.
#[test]
fn every_preflighted_suite_passes_the_vacuity_lint() {
    let (reach, refusals) = lint(&repo());
    let names: Vec<&str> = reach.keys().map(String::as_str).collect();
    println!("vacuity reach: {}", names.join(", "));
    assert_eq!(
        names, REACH,
        "the lint's reach moved; bump REACH deliberately when a preflighted suite lands or leaves"
    );
    assert_no_refusals(&refusals);
}

// ---- mutation proofs over fake suites, never a real suite edit ----

const FAKE_SUITE: &str = r#"grep -q 'kept \[x\]' "$RESULTS/step-1-out.txt"
grep -q '^  live: ' "$RESULTS/step-2-out.txt"
"#;

/// A preflight file whose consts witness `FAKE_SUITE` exactly, through a named raw-string
/// const, an inline grep, and a reason holding a comma.
const FAKE_PREFLIGHT: &str = "\
    const KEPT: &str = r\"kept \\[x\\]\";\n\
    const PREFLIGHT_GREPS: [(u32, &str); 1] = [(1, KEPT)];\n\
    const LIVE_ONLY: [(u32, &str, &str); 1] = [\n\
        // the reader skips comments\n\
        (2, \"^  live: \", \"needs the board, live\"),\n\
    ];\n";

#[test]
fn a_fully_witnessed_fake_suite_passes() {
    assert_no_refusals(&suite_refusals("V-FAKE-1", FAKE_SUITE, FAKE_PREFLIGHT));
}

/// The vacuous direction: the preflight still asserts a grep the suite no longer runs, so it
/// can no longer fail against the suite's expectations.
#[test]
#[should_panic(
    expected = "V-FAKE-1: step 1 entry \"dropped\" names a grep the suite no longer runs"
)]
fn a_vacuous_preflight_is_refused() {
    let src = FAKE_PREFLIGHT.replace("[(1, KEPT)]", "[(1, KEPT), (1, \"dropped\")]");
    assert_no_refusals(&suite_refusals("V-FAKE-1", FAKE_SUITE, &src));
}

/// The unwitnessed direction: a suite grep no preflight consumes and no reason names.
#[test]
#[should_panic(
    expected = "V-FAKE-1: step 3 grep \"new\" has neither a preflight nor a live-only reason"
)]
fn an_unwitnessed_suite_grep_is_refused() {
    let suite = format!("{FAKE_SUITE}grep -q 'new' \"$RESULTS/step-3-out.txt\"\n");
    assert_no_refusals(&suite_refusals("V-FAKE-1", &suite, FAKE_PREFLIGHT));
}
