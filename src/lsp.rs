//! A minimal LSP client that asks a language server for semantic tokens, giving
//! up after a short timeout.

use crate::analyzer::{Analyzer, AnalyzerResult, SemanticKind, SemanticModel, SemanticSpan};
use crate::config::{self, ServerConfig};
use crate::language;

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

// How long a language server gets to answer before jz falls back to
// tree-sitter. Printing the file always wins over waiting on a server.
const TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone)]
pub struct SemanticToken {
    pub line: usize,
    pub start: usize,
    pub length: usize,
    pub token_type: usize,
}

#[derive(Debug, Clone)]
pub struct SemanticInfo {
    pub tokens: Vec<SemanticToken>,
    pub legend: Vec<String>,
}

struct Lsp {
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl Lsp {
    fn request(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<Value, Box<dyn std::error::Error>> {
        let id = self.next_id;
        self.next_id += 1;

        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });

        self.send(message)?;

        loop {
            let mut content_length = None;

            loop {
                let mut line = String::new();

                if self.stdout.read_line(&mut line)? == 0 {
                    return Err("server closed its output".into());
                }

                if line == "\r\n" {
                    break;
                }

                if let Some(value) = line.strip_prefix("Content-Length: ") {
                    content_length = Some(value.trim().parse::<usize>()?);
                }
            }

            let length = content_length.ok_or("missing Content-Length")?;

            let mut body = vec![0u8; length];
            self.stdout.read_exact(&mut body)?;

            let response: Value = serde_json::from_slice(&body)?;

            if response.get("id") == Some(&json!(id)) {
                if let Some(error) = response.get("error") {
                    return Err(format!("LSP error: {error}").into());
                }

                return Ok(response["result"].clone());
            }
        }
    }

    fn notify(&mut self, method: &str, params: Value) -> Result<(), Box<dyn std::error::Error>> {
        let message = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        });

        self.send(message)
    }

    fn send(&mut self, message: Value) -> Result<(), Box<dyn std::error::Error>> {
        let body = serde_json::to_vec(&message)?;

        write!(self.stdin, "Content-Length: {}\r\n\r\n", body.len())?;

        self.stdin.write_all(&body)?;
        self.stdin.flush()?;

        Ok(())
    }
}

pub fn semantic_tokens(
    server: &ServerConfig,
    language_id: &str,
    path: &Path,
    source: &str,
) -> Result<SemanticInfo, Box<dyn std::error::Error>> {
    let canonical = path.canonicalize()?;

    let uri = format!("file://{}", canonical.display());

    let mut child = Command::new(&server.command)
        .args(&server.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(if crate::debug_enabled() {
            Stdio::inherit()
        } else {
            Stdio::null()
        })
        .spawn()?;

    let mut lsp = Lsp {
        stdin: child.stdin.take().unwrap(),
        stdout: BufReader::new(child.stdout.take().unwrap()),
        next_id: 1,
    };

    // The conversation runs on its own thread so a server that hangs, or
    // never reads its input, can't stall printing. Killing the server closes
    // its pipes, which ends the thread.
    let (sender, receiver) = mpsc::channel();
    let command = server.command.clone();
    let language_id = language_id.to_owned();
    let source = source.to_owned();

    thread::spawn(move || {
        let result = exchange(&mut lsp, &command, &language_id, &uri, &source)
            .map_err(|error| error.to_string());

        let _ = sender.send(result);
    });

    let result = receiver.recv_timeout(TIMEOUT);

    let _ = child.kill();
    let _ = child.wait();

    match result {
        Ok(Ok(info)) => Ok(info),
        Ok(Err(error)) => Err(error.into()),
        Err(_) => Err(format!(
            "{} did not answer within {}s",
            server.command,
            TIMEOUT.as_secs()
        )
        .into()),
    }
}

fn exchange(
    lsp: &mut Lsp,
    command: &str,
    language_id: &str,
    uri: &str,
    source: &str,
) -> Result<SemanticInfo, Box<dyn std::error::Error>> {
    let initialize = json!({
        "processId": std::process::id(),

        "clientInfo": {
            "name": "jz",
            "version": "0.1.0"
        },

        "rootUri": null,

        "capabilities": {
            "textDocument": {
                "semanticTokens": {
                    "dynamicRegistration": false,

                    "requests": {
                        "range": false,
                        "full": true
                    },

                    "tokenTypes": [
                        "namespace",
                        "type",
                        "class",
                        "enum",
                        "interface",
                        "struct",
                        "typeParameter",
                        "parameter",
                        "variable",
                        "property",
                        "enumMember",
                        "event",
                        "function",
                        "method",
                        "macro",
                        "label",
                        "comment",
                        "string",
                        "keyword",
                        "number",
                        "regexp",
                        "operator",
                        "decorator"
                    ],

                    "tokenModifiers": [
                        "declaration",
                        "definition",
                        "readonly",
                        "static",
                        "deprecated",
                        "abstract",
                        "async",
                        "modification",
                        "documentation",
                        "defaultLibrary"
                    ],

                    "formats": ["relative"]
                }
            }
        }
    });

    let initialize_result = lsp.request("initialize", initialize)?;

    let semantic_provider = initialize_result
        .get("capabilities")
        .and_then(|x| x.get("semanticTokensProvider"))
        .ok_or("LSP does not provide semantic tokens")?;

    let legend = semantic_provider
        .get("legend")
        .ok_or("LSP did not provide a semantic-token legend")?;

    let token_types = legend
        .get("tokenTypes")
        .and_then(Value::as_array)
        .ok_or("invalid semantic-token legend")?;

    let legend: Vec<String> = token_types
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();

    debug!("jz: connected to {command}");

    debug!("jz: server provides {} semantic token types", legend.len());

    for (index, name) in legend.iter().enumerate() {
        debug!("jz:   {index} → {name}");
    }

    lsp.notify("initialized", json!({}))?;

    lsp.notify(
        "textDocument/didOpen",
        json!({
            "textDocument": {
                "uri": uri,
                "languageId": language_id,
                "version": 1,
                "text": source
            }
        }),
    )?;

    let result = lsp.request(
        "textDocument/semanticTokens/full",
        json!({
            "textDocument": {
                "uri": uri
            }
        }),
    )?;

    let data = result
        .get("data")
        .and_then(Value::as_array)
        .ok_or("invalid semantic token response")?;

    let mut tokens = Vec::new();

    let mut line = 0usize;
    let mut character = 0usize;

    for chunk in data.chunks(5) {
        if chunk.len() != 5 {
            break;
        }

        let delta_line = chunk[0].as_u64().unwrap_or(0) as usize;

        let delta_start = chunk[1].as_u64().unwrap_or(0) as usize;

        let length = chunk[2].as_u64().unwrap_or(0) as usize;

        let token_type = chunk[3].as_u64().unwrap_or(0) as usize;

        line += delta_line;

        if delta_line == 0 {
            character += delta_start;
        } else {
            character = delta_start;
        }

        tokens.push(SemanticToken {
            line,
            start: character,
            length,
            token_type,
        });
    }

    Ok(SemanticInfo { tokens, legend })
}

pub struct LspAnalyzer {
    language: String,
    server: ServerConfig,
}

impl LspAnalyzer {
    pub fn new(language: &str, server: ServerConfig) -> Self {
        Self {
            language: language.to_string(),
            server,
        }
    }

    fn remember(&self, legend: &[String], semantic_tokens: bool) {
        if let Err(error) =
            config::save_cache(&self.language, &self.server, legend, semantic_tokens)
        {
            debug!("jz: could not write LSP cache: {error}");
        }
    }
}

impl Analyzer for LspAnalyzer {
    fn name(&self) -> &str {
        "LSP"
    }

    fn supports(&self, language: &str) -> bool {
        config::server_for(language).is_some()
    }

    fn analyze(
        &mut self,
        path: &Path,
        source: &str,
    ) -> Result<AnalyzerResult, Box<dyn std::error::Error>> {
        let cached = config::fresh_cache(&self.language, &self.server);

        if cached
            .as_ref()
            .is_some_and(|cached| !cached.semantic_tokens)
        {
            debug!(
                "jz: {} cached as not providing semantic tokens (delete {} to recheck)",
                self.server.command,
                config::cache_file(&self.language).display()
            );

            return Ok(AnalyzerResult::Unsupported);
        }

        let language_id = language::by_name(&self.language).map_or("plaintext", |x| x.lsp_id);

        match semantic_tokens(&self.server, language_id, path, source) {
            Ok(info) => {
                if cached.is_none() {
                    self.remember(&info.legend, true);
                }

                let spans = info
                    .tokens
                    .into_iter()
                    .map(|token| {
                        let name = info
                            .legend
                            .get(token.token_type)
                            .map(String::as_str)
                            .unwrap_or("unknown");

                        SemanticSpan {
                            line: token.line,
                            start: token.start,
                            length: token.length,
                            kind: semantic_kind(name),
                        }
                    })
                    .collect();

                Ok(AnalyzerResult::Success(SemanticModel { spans }))
            }

            Err(error)
                if error
                    .to_string()
                    .contains("does not provide semantic tokens") =>
            {
                self.remember(&[], false);

                Ok(AnalyzerResult::Unsupported)
            }

            Err(error) => Err(error),
        }
    }
}

fn semantic_kind(name: &str) -> SemanticKind {
    match name {
        "comment" => SemanticKind::Comment,

        "keyword" | "selfKeyword" | "selfTypeKeyword" => SemanticKind::Keyword,

        "string" | "stringEscape" | "escapeSequence" | "formatSpecifier" => SemanticKind::String,

        "number" => SemanticKind::Number,

        "function" => SemanticKind::Function,

        "method" => SemanticKind::Method,

        "type" | "class" | "struct" | "enum" | "interface" | "typeParameter" | "typeAlias"
        | "union" => SemanticKind::Type,

        "variable" | "const" | "constParameter" => SemanticKind::Variable,

        "parameter" => SemanticKind::Parameter,

        "property" => SemanticKind::Property,

        "operator" | "arithmetic" | "comparison" | "logical" | "bitwise" | "negation" => {
            SemanticKind::Operator
        }

        "builtinType" | "builtinAttribute" => SemanticKind::Builtin,

        "boolean" => SemanticKind::Boolean,

        "character" => SemanticKind::Character,

        "macro" | "macroBang" | "procMacro" | "derive" | "deriveHelper" => SemanticKind::Macro,

        "attribute" | "attributeBracket" | "toolModule" => SemanticKind::Attribute,

        "punctuation" | "angle" | "brace" | "bracket" | "colon" | "comma" | "dot"
        | "parenthesis" | "semicolon" => SemanticKind::Punctuation,

        "lifetime" => SemanticKind::Lifetime,

        "invalidEscapeSequence" | "unresolvedReference" => SemanticKind::Invalid,

        _ => SemanticKind::Unknown,
    }
}
