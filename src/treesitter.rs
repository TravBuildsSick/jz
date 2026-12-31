//! The tree-sitter analyzer: grammars, highlight queries and the layering that
//! turns parse trees into colored spans.

use crate::analyzer::{Analyzer, AnalyzerResult, SemanticKind, SemanticModel, SemanticSpan};

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::Path;
use tree_sitter::{Language, Node, Parser, Query, QueryCursor, QueryError, StreamingIterator};
use tree_sitter_language::LanguageFn;

use SemanticKind::*;

// Layers, each painted over the previous one:
//   1. generic rules for anonymous tokens (keywords, operators, punctuation)
//   2. `nodes`: named node kinds that always mean the same thing
//   3. `highlights`: upstream highlight queries shipped with the grammar crate
//   4. `overrides`: our own query in queries/, for what upstream misses or gets wrong
//   5. `locals`: references to a local definition take the definition's color
// then `injections` highlight embedded code (markdown fences, HTML <script>)
// with that language's config, over the host's colors.
struct LanguageConfig {
    name: &'static str,
    grammar: LanguageFn,
    nodes: &'static [(&'static str, SemanticKind)],
    highlights: &'static [&'static str],
    // Upstream queries disagree on precedence: some list catch-alls like
    // `(identifier) @variable` first and expect later patterns to win, others last.
    first_match_wins: bool,
    overrides: &'static str,
    locals: &'static [&'static str],
    // Upstream injection queries: markdown code fences, HTML <script>, etc.
    injections: &'static [&'static str],
}

static LANGUAGES: &[LanguageConfig] = &[
    LanguageConfig {
        name: "python",
        grammar: tree_sitter_python::LANGUAGE,
        nodes: &[
            ("comment", Comment),
            ("string", String),
            ("integer", Number),
            ("float", Number),
            ("true", Boolean),
            ("false", Boolean),
            ("none", Builtin),
            ("decorator", Attribute),
            ("type", Type),
        ],
        highlights: &[tree_sitter_python::HIGHLIGHTS_QUERY],
        first_match_wins: false,
        overrides: include_str!("../queries/python.scm"),
        locals: &[include_str!("../queries/python-locals.scm")],
        injections: &[],
    },
    LanguageConfig {
        name: "javascript",
        grammar: tree_sitter_javascript::LANGUAGE,
        nodes: &[
            ("comment", Comment),
            ("hash_bang_line", Comment),
            ("string", String),
            ("template_string", String),
            ("regex", String),
            ("number", Number),
            ("true", Boolean),
            ("false", Boolean),
            ("null", Builtin),
            ("undefined", Builtin),
            ("property_identifier", Property),
        ],
        highlights: &[
            tree_sitter_javascript::HIGHLIGHT_QUERY,
            tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
        ],
        first_match_wins: false,
        overrides: include_str!("../queries/javascript.scm"),
        locals: &[tree_sitter_javascript::LOCALS_QUERY],
        injections: &[tree_sitter_javascript::INJECTIONS_QUERY],
    },
    LanguageConfig {
        name: "json",
        grammar: tree_sitter_json::LANGUAGE,
        nodes: &[
            ("comment", Comment),
            ("string", String),
            ("number", Number),
            ("true", Boolean),
            ("false", Boolean),
            ("null", Builtin),
        ],
        highlights: &[tree_sitter_json::HIGHLIGHTS_QUERY],
        first_match_wins: true,
        overrides: include_str!("../queries/json.scm"),
        locals: &[],
        injections: &[],
    },
    LanguageConfig {
        name: "typescript",
        grammar: tree_sitter_typescript::LANGUAGE_TYPESCRIPT,
        nodes: TYPESCRIPT_NODES,
        highlights: &[
            tree_sitter_javascript::HIGHLIGHT_QUERY,
            tree_sitter_typescript::HIGHLIGHTS_QUERY,
        ],
        first_match_wins: false,
        overrides: include_str!("../queries/typescript.scm"),
        locals: &[
            tree_sitter_javascript::LOCALS_QUERY,
            tree_sitter_typescript::LOCALS_QUERY,
        ],
        injections: &[tree_sitter_javascript::INJECTIONS_QUERY],
    },
    LanguageConfig {
        name: "tsx",
        grammar: tree_sitter_typescript::LANGUAGE_TSX,
        nodes: TYPESCRIPT_NODES,
        highlights: &[
            tree_sitter_javascript::HIGHLIGHT_QUERY,
            tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
            tree_sitter_typescript::HIGHLIGHTS_QUERY,
        ],
        first_match_wins: false,
        overrides: include_str!("../queries/typescript.scm"),
        locals: &[
            tree_sitter_javascript::LOCALS_QUERY,
            tree_sitter_typescript::LOCALS_QUERY,
        ],
        injections: &[tree_sitter_javascript::INJECTIONS_QUERY],
    },
    LanguageConfig {
        name: "go",
        grammar: tree_sitter_go::LANGUAGE,
        nodes: &[
            ("comment", Comment),
            ("interpreted_string_literal", String),
            ("raw_string_literal", String),
            ("rune_literal", Character),
            ("int_literal", Number),
            ("float_literal", Number),
            ("imaginary_literal", Number),
            ("true", Boolean),
            ("false", Boolean),
            ("nil", Builtin),
            ("iota", Builtin),
            ("type_identifier", Type),
            ("field_identifier", Property),
        ],
        highlights: &[tree_sitter_go::HIGHLIGHTS_QUERY],
        first_match_wins: true,
        overrides: include_str!("../queries/go.scm"),
        locals: &[include_str!("../queries/go-locals.scm")],
        injections: &[],
    },
    LanguageConfig {
        name: "c",
        grammar: tree_sitter_c::LANGUAGE,
        nodes: C_NODES,
        highlights: &[tree_sitter_c::HIGHLIGHT_QUERY],
        first_match_wins: false,
        overrides: include_str!("../queries/c.scm"),
        locals: &[include_str!("../queries/c-locals.scm")],
        injections: &[],
    },
    LanguageConfig {
        name: "cpp",
        grammar: tree_sitter_cpp::LANGUAGE,
        nodes: &[
            ("comment", Comment),
            ("string_literal", String),
            ("raw_string_literal", String),
            ("system_lib_string", String),
            ("char_literal", Character),
            ("number_literal", Number),
            ("true", Boolean),
            ("false", Boolean),
            ("null", Builtin),
            ("this", Keyword),
            ("primitive_type", Builtin),
            ("type_identifier", Type),
            ("namespace_identifier", Type),
            ("field_identifier", Property),
        ],
        highlights: &[
            tree_sitter_c::HIGHLIGHT_QUERY,
            tree_sitter_cpp::HIGHLIGHT_QUERY,
        ],
        first_match_wins: false,
        overrides: include_str!("../queries/c.scm"),
        locals: &[include_str!("../queries/c-locals.scm")],
        injections: &[],
    },
    LanguageConfig {
        name: "java",
        grammar: tree_sitter_java::LANGUAGE,
        nodes: &[
            ("line_comment", Comment),
            ("block_comment", Comment),
            ("string_literal", String),
            ("character_literal", Character),
            ("decimal_integer_literal", Number),
            ("hex_integer_literal", Number),
            ("octal_integer_literal", Number),
            ("binary_integer_literal", Number),
            ("decimal_floating_point_literal", Number),
            ("hex_floating_point_literal", Number),
            ("true", Boolean),
            ("false", Boolean),
            ("null_literal", Builtin),
            ("type_identifier", Type),
            ("integral_type", Builtin),
            ("floating_point_type", Builtin),
            ("boolean_type", Builtin),
            ("void_type", Builtin),
            ("marker_annotation", Attribute),
            ("annotation", Attribute),
        ],
        highlights: &[tree_sitter_java::HIGHLIGHTS_QUERY],
        first_match_wins: false,
        overrides: include_str!("../queries/java.scm"),
        locals: &[include_str!("../queries/java-locals.scm")],
        injections: &[],
    },
    LanguageConfig {
        name: "ruby",
        grammar: tree_sitter_ruby::LANGUAGE,
        nodes: &[
            ("comment", Comment),
            ("string", String),
            ("heredoc_body", String),
            ("simple_symbol", String),
            ("delimited_symbol", String),
            ("regex", String),
            ("integer", Number),
            ("float", Number),
            ("true", Boolean),
            ("false", Boolean),
            ("nil", Builtin),
            ("self", Keyword),
            ("constant", Type),
            ("instance_variable", Property),
            ("class_variable", Property),
            ("global_variable", Builtin),
        ],
        highlights: &[tree_sitter_ruby::HIGHLIGHTS_QUERY],
        first_match_wins: false,
        overrides: include_str!("../queries/ruby.scm"),
        locals: &[tree_sitter_ruby::LOCALS_QUERY],
        injections: &[],
    },
    LanguageConfig {
        name: "shell",
        grammar: tree_sitter_bash::LANGUAGE,
        nodes: &[
            ("comment", Comment),
            ("string", String),
            ("raw_string", String),
            ("ansi_c_string", String),
            ("heredoc_body", String),
            ("number", Number),
            ("variable_name", Variable),
            ("command_name", Function),
        ],
        highlights: &[tree_sitter_bash::HIGHLIGHT_QUERY],
        first_match_wins: false,
        overrides: "",
        locals: &[],
        injections: &[],
    },
    LanguageConfig {
        name: "yaml",
        grammar: tree_sitter_yaml::LANGUAGE,
        nodes: &[
            ("comment", Comment),
            ("double_quote_scalar", String),
            ("single_quote_scalar", String),
            ("block_scalar", String),
            ("integer_scalar", Number),
            ("float_scalar", Number),
            ("boolean_scalar", Boolean),
            ("null_scalar", Builtin),
            ("anchor", Lifetime),
            ("alias", Lifetime),
            ("tag", Type),
        ],
        highlights: &[tree_sitter_yaml::HIGHLIGHTS_QUERY],
        first_match_wins: false,
        overrides: "",
        locals: &[],
        injections: &[],
    },
    LanguageConfig {
        name: "toml",
        grammar: tree_sitter_toml_ng::LANGUAGE,
        nodes: &[
            ("comment", Comment),
            ("string", String),
            ("integer", Number),
            ("float", Number),
            ("boolean", Boolean),
            ("offset_date_time", Number),
            ("local_date_time", Number),
            ("local_date", Number),
            ("local_time", Number),
            ("bare_key", Property),
            ("quoted_key", Property),
        ],
        highlights: &[tree_sitter_toml_ng::HIGHLIGHTS_QUERY],
        first_match_wins: false,
        overrides: include_str!("../queries/toml.scm"),
        locals: &[],
        injections: &[],
    },
    LanguageConfig {
        name: "html",
        grammar: tree_sitter_html::LANGUAGE,
        nodes: &[
            ("comment", Comment),
            ("doctype", Keyword),
            ("tag_name", Keyword),
            ("erroneous_end_tag_name", Invalid),
            ("attribute_name", Attribute),
            ("attribute_value", String),
            ("quoted_attribute_value", String),
            ("entity", Character),
        ],
        highlights: &[tree_sitter_html::HIGHLIGHTS_QUERY],
        first_match_wins: false,
        overrides: include_str!("../queries/html.scm"),
        locals: &[],
        injections: &[tree_sitter_html::INJECTIONS_QUERY],
    },
    LanguageConfig {
        name: "css",
        grammar: tree_sitter_css::LANGUAGE,
        nodes: &[
            ("comment", Comment),
            ("string_value", String),
            ("integer_value", Number),
            ("float_value", Number),
            ("color_value", Number),
            ("tag_name", Keyword),
            ("class_name", Type),
            ("id_name", Type),
            ("property_name", Property),
            ("function_name", Function),
            ("at_keyword", Keyword),
            ("important", Keyword),
        ],
        highlights: &[tree_sitter_css::HIGHLIGHTS_QUERY],
        first_match_wins: false,
        overrides: "",
        locals: &[],
        injections: &[],
    },
    LanguageConfig {
        name: "markdown",
        grammar: tree_sitter_md::LANGUAGE,
        nodes: &[
            ("atx_heading", Keyword),
            ("setext_heading", Keyword),
            ("fenced_code_block", String),
            ("indented_code_block", String),
            ("block_quote", Comment),
        ],
        highlights: &[tree_sitter_md::HIGHLIGHT_QUERY_BLOCK],
        first_match_wins: false,
        overrides: "",
        locals: &[],
        injections: &[tree_sitter_md::INJECTION_QUERY_BLOCK],
    },
    LanguageConfig {
        name: "markdown_inline",
        grammar: tree_sitter_md::INLINE_LANGUAGE,
        nodes: &[("code_span", String)],
        highlights: &[tree_sitter_md::HIGHLIGHT_QUERY_INLINE],
        first_match_wins: false,
        overrides: "",
        locals: &[],
        injections: &[tree_sitter_md::INJECTION_QUERY_INLINE],
    },
    LanguageConfig {
        name: "rust",
        grammar: tree_sitter_rust::LANGUAGE,
        nodes: &[
            ("line_comment", Comment),
            ("block_comment", Comment),
            ("string_literal", String),
            ("raw_string_literal", String),
            ("char_literal", Character),
            ("integer_literal", Number),
            ("float_literal", Number),
            ("boolean_literal", Boolean),
            ("primitive_type", Builtin),
            ("type_identifier", Type),
            ("field_identifier", Property),
            ("lifetime", Lifetime),
            ("attribute_item", Attribute),
            ("inner_attribute_item", Attribute),
            ("self", Keyword),
            ("metavariable", Macro),
        ],
        highlights: &[tree_sitter_rust::HIGHLIGHTS_QUERY],
        first_match_wins: false,
        overrides: include_str!("../queries/rust.scm"),
        locals: &[include_str!("../queries/rust-locals.scm")],
        injections: &[tree_sitter_rust::INJECTIONS_QUERY],
    },
];

static TYPESCRIPT_NODES: &[(&str, SemanticKind)] = &[
    ("comment", Comment),
    ("hash_bang_line", Comment),
    ("string", String),
    ("template_string", String),
    ("regex", String),
    ("number", Number),
    ("true", Boolean),
    ("false", Boolean),
    ("null", Builtin),
    ("undefined", Builtin),
    ("property_identifier", Property),
    ("type_identifier", Type),
    ("predefined_type", Builtin),
];

static C_NODES: &[(&str, SemanticKind)] = &[
    ("comment", Comment),
    ("string_literal", String),
    ("system_lib_string", String),
    ("char_literal", Character),
    ("number_literal", Number),
    ("true", Boolean),
    ("false", Boolean),
    ("null", Builtin),
    ("primitive_type", Builtin),
    ("type_identifier", Type),
    ("field_identifier", Property),
];

fn config_for(language: &str) -> Option<&'static LanguageConfig> {
    LANGUAGES.iter().find(|config| config.name == language)
}

// Injections name languages the way people write them, e.g. a ```Py code fence.
fn config_for_injection(name: &str) -> Option<&'static LanguageConfig> {
    config_for(name).or_else(|| config_for(crate::language::by_any_name(name)?.name))
}

pub struct TreeSitterAnalyzer {
    language: std::string::String,
}

impl TreeSitterAnalyzer {
    pub fn new(language: &str) -> Self {
        Self {
            language: language.to_string(),
        }
    }
}

impl Analyzer for TreeSitterAnalyzer {
    fn name(&self) -> &str {
        "tree-sitter"
    }

    fn supports(&self, language: &str) -> bool {
        config_for(language).is_some()
    }

    fn analyze(
        &mut self,
        _path: &Path,
        source: &str,
    ) -> Result<AnalyzerResult, Box<dyn std::error::Error>> {
        let Some(config) = config_for(&self.language) else {
            return Ok(AnalyzerResult::Unsupported);
        };

        let mut paint: Vec<Option<SemanticKind>> = vec![None; source.len()];

        if !Highlighter::default().highlight(config, source, &[], &mut paint, 0)? {
            return Ok(AnalyzerResult::Unsupported);
        }

        Ok(AnalyzerResult::Success(SemanticModel {
            spans: spans_from_paint(source, &paint),
        }))
    }
}

const MAX_INJECTION_DEPTH: usize = 4;

struct CompiledQueries {
    language: Language,
    highlights: Query,
    upstream_len: usize,
    locals: Option<Query>,
    injections: Option<Query>,
}

impl CompiledQueries {
    fn new(config: &LanguageConfig) -> Result<Self, QueryError> {
        let language = Language::from(config.grammar);

        // One query so pattern indices order upstream patterns before our overrides.
        let mut highlights = config.highlights.join("\n");
        highlights.push('\n');

        let upstream_len = highlights.len();

        highlights.push_str(config.overrides);

        let optional = |sources: &[&str]| {
            if sources.is_empty() {
                Ok(None)
            } else {
                Query::new(&language, &sources.join("\n")).map(Some)
            }
        };

        Ok(Self {
            highlights: Query::new(&language, &highlights)?,
            upstream_len,
            locals: optional(config.locals)?,
            injections: optional(config.injections)?,
            language,
        })
    }
}

// Compiled queries are cached per language, since a markdown file injects the
// inline grammar once per paragraph.
#[derive(Default)]
struct Highlighter {
    compiled: HashMap<&'static str, CompiledQueries>,
}

impl Highlighter {
    // Returns false when the parser gives up on the source.
    fn highlight(
        &mut self,
        config: &'static LanguageConfig,
        source: &str,
        ranges: &[tree_sitter::Range],
        paint: &mut [Option<SemanticKind>],
        depth: usize,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        if !self.compiled.contains_key(config.name) {
            self.compiled
                .insert(config.name, CompiledQueries::new(config)?);
        }

        let compiled = &self.compiled[config.name];

        let mut parser = Parser::new();
        parser.set_language(&compiled.language)?;

        if !ranges.is_empty() {
            parser.set_included_ranges(ranges)?;
        }

        let Some(tree) = parser.parse(source, None) else {
            return Ok(false);
        };

        let root = tree.root_node();

        paint_nodes(root, config, paint);

        let locals = match &compiled.locals {
            Some(query) => resolve_locals(query, root, source),
            None => Locals::default(),
        };

        paint_captures(
            &compiled.highlights,
            config,
            compiled.upstream_len,
            &locals,
            root,
            source,
            paint,
        );

        paint_references(&locals, paint);

        let injections = match &compiled.injections {
            Some(query) if depth < MAX_INJECTION_DEPTH => find_injections(query, root, source),
            _ => Vec::new(),
        };

        for (language, ranges) in injections {
            if let Some(injected) = config_for_injection(&language) {
                self.highlight(injected, source, &ranges, paint, depth + 1)?;
            }
        }

        Ok(true)
    }
}

// Follows tree-sitter's injection conventions: an `@injection.content` capture,
// the language from `@injection.language` or `#set! injection.language`, and the
// `injection.combined` and `injection.include-children` settings.
fn find_injections(
    query: &Query,
    root: Node,
    source: &str,
) -> Vec<(std::string::String, Vec<tree_sitter::Range>)> {
    let names = query.capture_names();

    let mut separate = Vec::new();
    let mut combined: Vec<(std::string::String, Vec<tree_sitter::Range>)> = Vec::new();

    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, root, source.as_bytes());

    while let Some(query_match) = matches.next() {
        let settings = query.property_settings(query_match.pattern_index);
        let setting = |key: &str| settings.iter().find(|setting| &*setting.key == key);

        let mut language = setting("injection.language")
            .and_then(|setting| setting.value.as_deref())
            .map(str::to_string);

        let mut content = None;

        for capture in query_match.captures() {
            match names[capture.index as usize] {
                "injection.language" => {
                    language = Some(source[capture.node.byte_range()].trim().to_string());
                }
                "injection.content" => content = Some(capture.node),
                _ => {}
            }
        }

        let (Some(language), Some(content)) = (language, content) else {
            continue;
        };

        let ranges = if setting("injection.include-children").is_some() {
            vec![content.range()]
        } else {
            ranges_without_children(content)
        };

        if ranges.is_empty() {
            continue;
        }

        if setting("injection.combined").is_none() {
            separate.push((language, ranges));
        } else if let Some((_, all)) = combined.iter_mut().find(|(name, _)| *name == language) {
            all.extend(ranges);
        } else {
            combined.push((language, ranges));
        }
    }

    for (_, ranges) in &mut combined {
        ranges.sort_by_key(|range| range.start_byte);
        ranges.dedup_by_key(|range| range.start_byte);
    }

    separate.extend(combined);
    separate
}

fn ranges_without_children(node: Node) -> Vec<tree_sitter::Range> {
    let mut ranges = Vec::new();

    let mut start_byte = node.start_byte();
    let mut start_point = node.start_position();

    let mut cursor = node.walk();

    // Only named children: markdown's inline nodes also hold anonymous
    // punctuation tokens that belong to the injected text.
    for child in node.named_children(&mut cursor) {
        if child.start_byte() > start_byte {
            ranges.push(tree_sitter::Range {
                start_byte,
                end_byte: child.start_byte(),
                start_point,
                end_point: child.start_position(),
            });
        }

        start_byte = child.end_byte();
        start_point = child.end_position();
    }

    if node.end_byte() > start_byte {
        ranges.push(tree_sitter::Range {
            start_byte,
            end_byte: node.end_byte(),
            start_point,
            end_point: node.end_position(),
        });
    }

    ranges
}

// Unknown clears, so e.g. an interpolation inside a string drops the string color.
fn paint_range(paint: &mut [Option<SemanticKind>], range: Range<usize>, kind: SemanticKind) {
    paint[range].fill(if kind == Unknown { None } else { Some(kind) });
}

fn paint_nodes(root: Node, config: &LanguageConfig, paint: &mut [Option<SemanticKind>]) {
    let mut cursor = root.walk();

    loop {
        let node = cursor.node();

        let kind = if node.is_named() {
            config
                .nodes
                .iter()
                .find(|(name, _)| *name == node.kind())
                .map(|(_, kind)| *kind)
        } else {
            anonymous_kind(node.kind())
        };

        if let Some(kind) = kind {
            paint_range(paint, node.byte_range(), kind);
        }

        if cursor.goto_first_child() {
            continue;
        }

        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

fn anonymous_kind(token: &str) -> Option<SemanticKind> {
    let first = token.chars().next()?;

    if first.is_alphabetic()
        && token
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == ' ')
    {
        return Some(Keyword);
    }

    if token.chars().all(|c| "()[]{},;.:\"'`".contains(c)) {
        return Some(Punctuation);
    }

    if token.chars().all(|c| c.is_ascii_punctuation()) {
        return Some(Operator);
    }

    None
}

fn paint_captures(
    query: &Query,
    config: &LanguageConfig,
    upstream_len: usize,
    locals: &Locals,
    root: Node,
    source: &str,
    paint: &mut [Option<SemanticKind>],
) {
    let names = query.capture_names();

    let mut captures = Vec::new();

    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, root, source.as_bytes());

    while let Some(query_match) = matches.next() {
        let pattern = query_match.pattern_index;

        // Predicates we can't evaluate leave the token to the other layers
        // rather than guess.
        if !query.general_predicates(pattern).is_empty() {
            continue;
        }

        let predicates_hold =
            query
                .property_predicates(pattern)
                .iter()
                .all(|(property, positive)| {
                    let node = property
                        .capture_id
                        .and_then(|id| {
                            query_match
                                .captures()
                                .iter()
                                .find(|capture| capture.index as usize == id)
                        })
                        .or(query_match.captures().first())
                        .map(|capture| capture.node.byte_range());

                    &*property.key == "local"
                        && node.is_some_and(|range| locals.is_local(&range) == *positive)
                });

        if !predicates_hold {
            continue;
        }

        let is_override = query.start_byte_for_pattern(pattern) >= upstream_len;

        let rank = if config.first_match_wins && !is_override {
            -(pattern as i64)
        } else {
            pattern as i64
        };

        for capture in query_match.captures() {
            if let Some(kind) = capture_kind(names[capture.index as usize]) {
                captures.push((capture.node.byte_range(), is_override, rank, kind));
            }
        }
    }

    // Outer nodes are painted before inner ones; for the same node the winning
    // pattern is painted last, and our overrides always win.
    captures.sort_by_key(|(range, is_override, rank, _)| {
        (
            range.start,
            std::cmp::Reverse(range.end),
            *is_override,
            *rank,
        )
    });

    for (range, _, _, kind) in captures {
        paint_range(paint, range, kind);
    }
}

#[derive(Default)]
struct Locals {
    definitions: HashSet<(usize, usize)>,
    references: HashMap<(usize, usize), Range<usize>>,
}

impl Locals {
    fn is_local(&self, range: &Range<usize>) -> bool {
        let key = (range.start, range.end);

        self.definitions.contains(&key) || self.references.contains_key(&key)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum LocalEvent {
    Scope { inherits: bool },
    Definition,
    Reference,
}

struct Scope<'a> {
    end: usize,
    inherits: bool,
    names: HashMap<&'a str, Range<usize>>,
}

// Walks scopes in document order, resolving each reference to the nearest
// definition of the same name that precedes it, as tree-sitter-highlight does.
fn resolve_locals(query: &Query, root: Node, source: &str) -> Locals {
    let names = query.capture_names();

    let mut events = Vec::new();

    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, root, source.as_bytes());

    while let Some(query_match) = matches.next() {
        let inherits = !query
            .property_settings(query_match.pattern_index)
            .iter()
            .any(|setting| {
                &*setting.key == "local.scope-inherits" && setting.value.as_deref() == Some("false")
            });

        for capture in query_match.captures() {
            let name = names[capture.index as usize];

            let event = if name == "local.scope" {
                LocalEvent::Scope { inherits }
            } else if name.starts_with("local.definition") {
                LocalEvent::Definition
            } else if name == "local.reference" {
                LocalEvent::Reference
            } else {
                continue;
            };

            let range = capture.node.byte_range();

            events.push((range.start, std::cmp::Reverse(range.end), event));
        }
    }

    events.sort();
    events.dedup();

    let mut locals = Locals::default();

    for (start, std::cmp::Reverse(end), event) in &events {
        if *event == LocalEvent::Definition {
            locals.definitions.insert((*start, *end));
        }
    }

    let mut scopes = vec![Scope {
        end: usize::MAX,
        inherits: false,
        names: HashMap::new(),
    }];

    for (start, std::cmp::Reverse(end), event) in events {
        while scopes.len() > 1 && scopes.last().is_some_and(|scope| scope.end <= start) {
            scopes.pop();
        }

        let text = &source[start..end];

        match event {
            LocalEvent::Scope { inherits } => scopes.push(Scope {
                end,
                inherits,
                names: HashMap::new(),
            }),

            LocalEvent::Definition => {
                if let Some(scope) = scopes.last_mut() {
                    scope.names.insert(text, start..end);
                }
            }

            LocalEvent::Reference if !locals.definitions.contains(&(start, end)) => {
                for scope in scopes.iter().rev() {
                    if let Some(definition) = scope.names.get(text) {
                        locals.references.insert((start, end), definition.clone());
                        break;
                    }

                    if !scope.inherits {
                        break;
                    }
                }
            }

            LocalEvent::Reference => {}
        }
    }

    locals
}

// Only plain identifiers are recolored, so a call site or property keeps its color.
fn paint_references(locals: &Locals, paint: &mut [Option<SemanticKind>]) {
    for (&(start, end), definition) in &locals.references {
        if !matches!(paint[start], None | Some(Variable)) {
            continue;
        }

        if let Some(kind) = paint[definition.start] {
            paint_range(paint, start..end, kind);
        }
    }
}

fn capture_kind(name: &str) -> Option<SemanticKind> {
    let mut name = name;

    loop {
        let kind = match name {
            "comment" => Some(Comment),
            "keyword" | "conditional" | "repeat" | "include" | "exception" => Some(Keyword),
            "string.special.key" => Some(Property),
            "string.escape" | "escape" | "character" => Some(Character),
            "string" => Some(String),
            "number" | "float" => Some(Number),
            "boolean" => Some(Boolean),
            "constant.builtin" | "variable.builtin" | "function.builtin" | "type.builtin" => {
                Some(Builtin)
            }
            "constant" => Some(Variable),
            "function.method" | "method" => Some(Method),
            "function.macro" | "macro" => Some(Macro),
            "function" => Some(Function),
            "constructor" | "type" | "module" | "namespace" => Some(Type),
            "variable.parameter" | "parameter" => Some(Parameter),
            "variable.member" | "property" | "field" => Some(Property),
            "variable" => Some(Variable),
            "operator" => Some(Operator),
            "punctuation" => Some(Punctuation),
            "attribute" | "decorator" => Some(Attribute),
            "label" => Some(Lifetime),
            "delimiter" => Some(Punctuation),
            "function.special" => Some(Macro),
            "tag.error" => Some(Invalid),
            "tag" => Some(Keyword),
            "charset" | "import" | "keyframes" | "media" | "supports" => Some(Keyword),
            "text.title" => Some(Keyword),
            "text.emphasis" | "markup.italic" => Some(Emphasis),
            "text.strong" | "markup.strong" => Some(Strong),
            "text.literal" | "text.uri" => Some(String),
            "text.reference" => Some(Property),
            "none" => Some(Unknown),
            "embedded" => Some(Unknown),
            _ => None,
        };

        if kind.is_some() {
            return kind;
        }

        name = &name[..name.rfind('.')?];
    }
}

fn spans_from_paint(source: &str, paint: &[Option<SemanticKind>]) -> Vec<SemanticSpan> {
    let mut spans = Vec::new();
    let mut line_start = 0;

    for (line_number, line_with_newline) in source.split_inclusive('\n').enumerate() {
        let line = line_with_newline
            .strip_suffix('\n')
            .unwrap_or(line_with_newline);

        let mut utf16_column = 0;
        let mut run_start = 0;
        let mut run_kind = None;

        for (offset, character) in line.char_indices() {
            let kind = paint[line_start + offset];

            if kind != run_kind {
                if let Some(kind) = run_kind {
                    spans.push(SemanticSpan {
                        line: line_number,
                        start: run_start,
                        length: utf16_column - run_start,
                        kind,
                    });
                }

                run_start = utf16_column;
                run_kind = kind;
            }

            utf16_column += character.len_utf16();
        }

        if let Some(kind) = run_kind {
            spans.push(SemanticSpan {
                line: line_number,
                start: run_start,
                length: utf16_column - run_start,
                kind,
            });
        }

        line_start += line_with_newline.len();
    }

    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_tables_name_real_node_kinds() {
        let mut unknown = Vec::new();

        for config in LANGUAGES {
            let language = Language::from(config.grammar);

            for (kind, _) in config.nodes {
                if language.id_for_node_kind(kind, true) == 0 {
                    unknown.push(format!("{}: {kind}", config.name));
                }
            }
        }

        assert!(unknown.is_empty(), "unknown node kinds: {unknown:?}");
    }

    #[test]
    fn every_language_has_a_grammar() {
        for language in crate::language::LANGUAGES {
            assert!(config_for(language.name).is_some(), "{}", language.name);
        }

        for config in LANGUAGES {
            let internal = config.name == "markdown_inline";

            assert!(
                internal || crate::language::by_name(config.name).is_some(),
                "{} has no entry in language.rs",
                config.name
            );
        }
    }

    #[test]
    fn queries_compile() {
        for config in LANGUAGES {
            if let Err(error) = CompiledQueries::new(config) {
                panic!("{}: {error}", config.name);
            }
        }
    }

    fn kinds_of(language: &str, source: &str, word: &str) -> Vec<SemanticKind> {
        let mut analyzer = TreeSitterAnalyzer::new(language);

        let Ok(AnalyzerResult::Success(model)) = analyzer.analyze(Path::new(""), source) else {
            panic!("{language}: analysis failed");
        };

        let line = source.lines().next().unwrap();

        model
            .spans
            .iter()
            .filter(|span| &line[span.start..span.start + span.length] == word)
            .map(|span| span.kind)
            .collect()
    }

    #[test]
    fn parameters_keep_their_color_in_bodies() {
        let cases = [
            (
                "python",
                "def f(a, *rest): return a + len(rest) + other",
                "rest",
            ),
            ("rust", "fn k(a: i32) -> i32 { let n = a; n + a }", "a"),
            ("go", "func h(a int) int { return a + b }", "a"),
            ("c", "int k(int a) { return a + G; }", "a"),
            ("java", "class C { int k(int a) { return a + g; } }", "a"),
            ("javascript", "function g(a) { return a + outer; }", "a"),
            ("ruby", "def hi(a) = a + helper", "a"),
        ];

        for (language, source, word) in cases {
            let kinds = kinds_of(language, source, word);

            assert!(
                kinds.len() >= 2 && kinds.iter().all(|kind| *kind == Parameter),
                "{language}: {word} colored {kinds:?}"
            );
        }
    }

    #[test]
    fn markdown_injects_inline_and_fenced_code() {
        let source = "Use `jz` here.\n\n```py\ndef f(a): return a\n```\n";

        let mut analyzer = TreeSitterAnalyzer::new("markdown");

        let Ok(AnalyzerResult::Success(model)) = analyzer.analyze(Path::new(""), source) else {
            panic!("markdown: analysis failed");
        };

        let lines: Vec<&str> = source.lines().collect();

        let kind_of = |line: usize, word: &str| {
            model
                .spans
                .iter()
                .find(|span| {
                    span.line == line && &lines[line][span.start..span.start + span.length] == word
                })
                .map(|span| span.kind)
        };

        assert_eq!(kind_of(0, "jz"), Some(String));
        assert_eq!(kind_of(3, "def"), Some(Keyword));
        assert_eq!(kind_of(3, "a"), Some(Parameter));
    }

    #[test]
    fn unresolved_names_stay_uncolored_or_variable() {
        let kinds = kinds_of("python", "def f(a): return a + other", "other");

        assert!(kinds.iter().all(|kind| *kind == Variable), "{kinds:?}");
    }

    // Where an upstream query has both a catch-all `(kind) @capture` and a more
    // specific pattern capturing the same kind, their order shows which
    // precedence the authors assumed.
    fn precedence_votes(config: &LanguageConfig) -> (usize, usize) {
        let language = Language::from(config.grammar);
        let source = config.highlights.join("\n");
        let query = Query::new(&language, &source).unwrap();

        let patterns: Vec<std::string::String> = (0..query.pattern_count())
            .map(|index| {
                let start = query.start_byte_for_pattern(index);
                let end = query.end_byte_for_pattern(index);

                source[start..end]
                    .lines()
                    .filter(|line| !line.trim_start().starts_with(';'))
                    .collect::<Vec<_>>()
                    .join(" ")
                    .trim()
                    .to_string()
            })
            .collect();

        let catch_all = |text: &str| {
            let rest = text.strip_prefix('(')?;
            let (kind, capture) = rest.split_once(") @")?;

            let simple = kind.chars().all(|c| c.is_alphanumeric() || c == '_')
                && !capture.contains([' ', '(', ')']);

            simple.then_some(kind.to_string())
        };

        let (mut first_wins, mut last_wins) = (0, 0);

        for (general_index, general) in patterns.iter().enumerate() {
            let Some(kind) = catch_all(general) else {
                continue;
            };

            let needle = format!("({kind}) @");

            for (specific_index, specific) in patterns.iter().enumerate() {
                if catch_all(specific).is_some() || !specific.contains(&needle) {
                    continue;
                }

                if general_index < specific_index {
                    last_wins += 1;
                } else {
                    first_wins += 1;
                }
            }
        }

        (first_wins, last_wins)
    }

    #[test]
    fn first_match_wins_agrees_with_query_order() {
        for config in LANGUAGES {
            let (first_wins, last_wins) = precedence_votes(config);

            // Mixed evidence (e.g. rust, css) can't settle it either way.
            if first_wins >= 2 * last_wins.max(1) {
                assert!(
                    config.first_match_wins,
                    "{}: query is ordered first-match-wins",
                    config.name
                );
            } else if last_wins >= 2 * first_wins.max(1) {
                assert!(
                    !config.first_match_wins,
                    "{}: query is ordered last-match-wins",
                    config.name
                );
            }
        }
    }
}
