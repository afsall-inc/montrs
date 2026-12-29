//! `montrs-lang` — declarative pipe language for `montrs-modeling`.

use montrs_modeling::{
    BoolOp, FaceSelector, PolyMesh, Vec3, bevel_faces, extrude_faces,
    face_normal, primitives, select_faces, solidify_mesh,
};
use std::collections::HashMap;

/// Errors produced while parsing or evaluating a pipe-language script.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum LangError {
    #[error("syntax error on line {line}: {message}")]
    Syntax { line: usize, message: String },
    #[error("unknown operation `{name}` on line {line}")]
    UnknownOp { name: String, line: usize },
    #[error("unknown variable `{name}` on line {line}")]
    UnknownVar { name: String, line: usize },
    #[error("operation `{name}` is not implemented on line {line}")]
    Unsupported { name: String, line: usize },
    #[error("operation `{name}` failed on line {line}: {message}")]
    Eval {
        name: String,
        line: usize,
        message: String,
    },
    #[error("assertion failed on line {line}: {message}")]
    Assertion { line: usize, message: String },
}

/// A planar cross-section collected from a `section(part, value[, axis])`
/// statement.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub part: String,
    pub axis: usize,
    pub value: f64,
    pub segments: Vec<[Vec3; 2]>,
}

/// Result of evaluating a pipe-language script.
#[derive(Debug, Clone)]
pub struct EvalResult {
    pub parts: Vec<(String, PolyMesh)>,
    pub last: String,
    pub sections: Vec<Section>,
}

impl EvalResult {
    pub fn part(&self, name: &str) -> Option<&PolyMesh> {
        self.parts.iter().find(|(n, _)| n == name).map(|(_, m)| m)
    }

    pub fn last_mesh(&self) -> Option<&PolyMesh> {
        self.part(&self.last)
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Ident(String),
    Num(f64),
    LParen,
    RParen,
    Comma,
    Pipe,
    Eq,
    Cmp(String),
    Str(String),
    LBracket,
    RBracket,
    End,
}

#[derive(Debug, Clone, PartialEq)]
enum Arg {
    Num(f64),
    List(Vec<f64>),
    Ident(String),
    Call(Box<Call>),
}

#[derive(Debug, Clone, PartialEq)]
struct Call {
    name: String,
    args: Vec<Arg>,
    line: usize,
}

#[derive(Debug, Clone)]
enum Head {
    Call(Call),
    Var(String),
}

#[derive(Debug, Clone)]
struct Statement {
    name: String,
    head: Head,
    pipes: Vec<Call>,
}

#[derive(Debug, Clone)]
struct AssertStmt {
    lhs: Arg,
    op: String,
    rhs: Arg,
    message: Option<String>,
    line: usize,
}

#[derive(Debug, Clone)]
enum ParsedLine {
    Assign(Statement),
    Assert(AssertStmt),
    BareCall(Call),
}

fn syntax(line: usize, message: impl Into<String>) -> LangError {
    LangError::Syntax {
        line,
        message: message.into(),
    }
}

fn lex(src: &str, line: usize) -> Result<Vec<Token>, LangError> {
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '#' {
            break;
        }
        match c {
            '(' => {
                out.push(Token::LParen);
                i += 1;
            }
            ')' => {
                out.push(Token::RParen);
                i += 1;
            }
            ',' => {
                out.push(Token::Comma);
                i += 1;
            }
            '|' => {
                out.push(Token::Pipe);
                i += 1;
            }
            '=' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    out.push(Token::Cmp("==".to_string()));
                    i += 2;
                } else {
                    out.push(Token::Eq);
                    i += 1;
                }
            }
            '<' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    out.push(Token::Cmp("<=".to_string()));
                    i += 2;
                } else {
                    out.push(Token::Cmp("<".to_string()));
                    i += 1;
                }
            }
            '>' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    out.push(Token::Cmp(">=".to_string()));
                    i += 2;
                } else {
                    out.push(Token::Cmp(">".to_string()));
                    i += 1;
                }
            }
            '!' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    out.push(Token::Cmp("!=".to_string()));
                    i += 2;
                } else {
                    return Err(syntax(
                        line,
                        "expected `!=` after `!`".to_string(),
                    ));
                }
            }
            '"' => {
                let start = i + 1;
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    i += 1;
                }
                if i >= chars.len() {
                    return Err(syntax(line, "unterminated string"));
                }
                out.push(Token::Str(chars[start..i].iter().collect()));
                i += 1;
            }
            '[' => {
                out.push(Token::LBracket);
                i += 1;
            }
            ']' => {
                out.push(Token::RBracket);
                i += 1;
            }
            _ if c.is_ascii_alphabetic() || c == '_' => {
                let start = i;
                i += 1;
                while i < chars.len()
                    && (chars[i].is_ascii_alphanumeric() || chars[i] == '_')
                {
                    i += 1;
                }
                out.push(Token::Ident(chars[start..i].iter().collect()));
            }
            _ if c.is_ascii_digit() || c == '.' || c == '-' || c == '+' => {
                let start = i;
                i += 1;
                while i < chars.len()
                    && (chars[i].is_ascii_digit() || chars[i] == '.')
                {
                    i += 1;
                }
                let text: String = chars[start..i].iter().collect();
                let num = text.parse::<f64>().map_err(|_| {
                    syntax(line, format!("invalid number `{text}`"))
                })?;
                out.push(Token::Num(num));
            }
            _ => {
                return Err(syntax(
                    line,
                    format!("unexpected character `{c}`"),
                ));
            }
        }
    }
    out.push(Token::End);
    Ok(out)
}

struct Parser {
    toks: Vec<Token>,
    pos: usize,
    line: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.toks[self.pos]
    }

    fn bump(&mut self) -> Token {
        let tok = self.toks[self.pos].clone();
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        tok
    }

    fn expect(&mut self, want: &Token, what: &str) -> Result<(), LangError> {
        if self.peek() == want {
            self.bump();
            Ok(())
        } else {
            Err(syntax(self.line, format!("expected {what}")))
        }
    }

    fn parse_statement(&mut self) -> Result<Statement, LangError> {
        let name = match self.bump() {
            Token::Ident(name) => name,
            _ => return Err(syntax(self.line, "expected part name")),
        };
        self.expect(&Token::Eq, "`=`")?;
        let head = match self.bump() {
            Token::Ident(name) => {
                if matches!(self.peek(), Token::LParen) {
                    Head::Call(self.parse_call(name)?)
                } else {
                    Head::Var(name)
                }
            }
            _ => {
                return Err(syntax(
                    self.line,
                    "expected primitive or variable",
                ));
            }
        };
        let mut pipes = Vec::new();
        while matches!(self.peek(), Token::Pipe) {
            self.bump();
            let name = match self.bump() {
                Token::Ident(name) => name,
                _ => {
                    return Err(syntax(
                        self.line,
                        "expected operation name after `|`",
                    ));
                }
            };
            pipes.push(self.parse_call(name)?);
        }
        if !matches!(self.peek(), Token::End) {
            return Err(syntax(self.line, "unexpected trailing tokens"));
        }
        Ok(Statement { name, head, pipes })
    }

    fn parse_line(&mut self) -> Result<ParsedLine, LangError> {
        if let Token::Ident(word) = self.peek()
            && word == "assert"
            && !matches!(
                self.toks.get(self.pos + 1),
                Some(Token::Eq) | Some(Token::LParen)
            )
        {
            self.bump();
            let lhs = self.parse_arg()?;
            let op = match self.bump() {
                Token::Cmp(op) => op,
                _ => {
                    return Err(syntax(
                        self.line,
                        "expected comparison operator",
                    ));
                }
            };
            let rhs = self.parse_arg()?;
            let message = if matches!(self.peek(), Token::Comma) {
                self.bump();
                match self.bump() {
                    Token::Str(s) => Some(s),
                    _ => {
                        return Err(syntax(
                            self.line,
                            "expected assert message string",
                        ));
                    }
                }
            } else {
                None
            };
            if !matches!(self.peek(), Token::End) {
                return Err(syntax(self.line, "unexpected trailing tokens"));
            }
            return Ok(ParsedLine::Assert(AssertStmt {
                lhs,
                op,
                rhs,
                message,
                line: self.line,
            }));
        }
        if matches!(self.peek(), Token::Ident(_))
            && matches!(self.toks.get(self.pos + 1), Some(Token::LParen))
        {
            let name = match self.bump() {
                Token::Ident(name) => name,
                _ => return Err(syntax(self.line, "expected call name")),
            };
            let call = self.parse_call(name)?;
            if !matches!(self.peek(), Token::End) {
                return Err(syntax(self.line, "unexpected trailing tokens"));
            }
            return Ok(ParsedLine::BareCall(call));
        }
        Ok(ParsedLine::Assign(self.parse_statement()?))
    }

    fn parse_call(&mut self, name: String) -> Result<Call, LangError> {
        self.expect(&Token::LParen, "`(`")?;
        let mut args = Vec::new();
        if matches!(self.peek(), Token::RParen) {
            self.bump();
            return Ok(Call {
                name,
                args,
                line: self.line,
            });
        }
        loop {
            args.push(self.parse_arg()?);
            match self.peek() {
                Token::Comma => {
                    self.bump();
                }
                Token::RParen => {
                    self.bump();
                    break;
                }
                _ => return Err(syntax(self.line, "expected `,` or `)`")),
            }
        }
        Ok(Call {
            name,
            args,
            line: self.line,
        })
    }

    fn parse_arg(&mut self) -> Result<Arg, LangError> {
        match self.bump() {
            Token::Num(n) => Ok(Arg::Num(n)),
            Token::Ident(s) => {
                if matches!(self.peek(), Token::LParen) {
                    let call = self.parse_call(s)?;
                    Ok(Arg::Call(Box::new(call)))
                } else {
                    Ok(Arg::Ident(s))
                }
            }
            Token::LBracket => {
                let mut nums = Vec::new();
                if matches!(self.peek(), Token::RBracket) {
                    self.bump();
                    return Ok(Arg::List(nums));
                }
                loop {
                    match self.bump() {
                        Token::Num(n) => nums.push(n),
                        _ => {
                            return Err(syntax(
                                self.line,
                                "expected number in list",
                            ));
                        }
                    }
                    match self.peek() {
                        Token::Comma => {
                            self.bump();
                        }
                        Token::RBracket => {
                            self.bump();
                            break;
                        }
                        _ => {
                            return Err(syntax(
                                self.line,
                                "expected `,` or `]`",
                            ));
                        }
                    }
                }
                Ok(Arg::List(nums))
            }
            _ => Err(syntax(self.line, "expected argument")),
        }
    }
}

fn num_args(call: &Call) -> Result<Vec<f64>, LangError> {
    let mut out = Vec::with_capacity(call.args.len());
    for arg in &call.args {
        match arg {
            Arg::Num(n) => out.push(*n),
            Arg::List(nums) => out.extend_from_slice(nums),
            Arg::Ident(_) | Arg::Call(_) => {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "expected numeric arguments".to_string(),
                });
            }
        }
    }
    Ok(out)
}

fn eval_primitive(call: &Call) -> Result<PolyMesh, LangError> {
    match call.name.as_str() {
        "box" => {
            let v = num_args(call)?;
            if v.len() != 3 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "box expects 3 arguments (x, y, z)".to_string(),
                });
            }
            Ok(primitives::box_mesh(v[0], v[1], v[2]))
        }
        "cyl" | "cylinder" => {
            let v = num_args(call)?;
            if v.len() != 2 && v.len() != 3 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "cyl expects 2 or 3 arguments".to_string(),
                });
            }
            let segments = if v.len() == 3 { v[2] as usize } else { 24 };
            Ok(primitives::cylinder_mesh(v[0], v[1], segments))
        }
        "sphere" => {
            let v = num_args(call)?;
            if v.len() != 1 && v.len() != 3 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "sphere expects 1 or 3 arguments".to_string(),
                });
            }
            let lon = if v.len() == 3 { v[1] as usize } else { 24 };
            let lat = if v.len() == 3 { v[2] as usize } else { 12 };
            Ok(primitives::sphere_mesh(v[0], lon, lat))
        }
        "tetra" | "tetrahedron" => Ok(primitives::tetrahedron_mesh()),
        "cut" | "union" | "intersect" | "difference" | "extrude" | "bevel"
        | "solidify" | "deform" | "subdiv" | "shell" | "loft" | "sweep"
        | "pattern_linear" | "pattern_radial" | "repair" | "decimate" => {
            Err(LangError::Unsupported {
                name: call.name.clone(),
                line: call.line,
            })
        }
        _ => Err(LangError::UnknownOp {
            name: call.name.clone(),
            line: call.line,
        }),
    }
}

fn parse_selector(arg: &Arg) -> Result<FaceSelector, String> {
    match arg {
        Arg::Ident(s) => match s.as_str() {
            "all" => Ok(FaceSelector::All),
            "top" => Ok(FaceSelector::Top),
            "bottom" => Ok(FaceSelector::Bottom),
            "front" => Ok(FaceSelector::Front),
            "back" => Ok(FaceSelector::Back),
            "left" => Ok(FaceSelector::Left),
            "right" => Ok(FaceSelector::Right),
            "sides" | "side" => Ok(FaceSelector::Sides),
            other => Err(format!("unknown selector `{other}`")),
        },
        Arg::Num(n) => Ok(FaceSelector::Op(*n as u32)),
        _ => Err("expected selector argument".to_string()),
    }
}

fn eval_tool_arg(
    call: &Call,
    env: &HashMap<String, PolyMesh>,
) -> Result<PolyMesh, LangError> {
    if call.args.len() != 1 {
        return Err(LangError::Eval {
            name: call.name.clone(),
            line: call.line,
            message: "boolean operation expects exactly one tool argument"
                .to_string(),
        });
    }
    match &call.args[0] {
        Arg::Call(tool) => eval_primitive(tool),
        Arg::Ident(name) => {
            env.get(name).cloned().ok_or_else(|| LangError::UnknownVar {
                name: name.clone(),
                line: call.line,
            })
        }
        _ => Err(LangError::Eval {
            name: call.name.clone(),
            line: call.line,
            message: "boolean operation argument must be a primitive call or \
                      part name"
                .to_string(),
        }),
    }
}

fn eval_op(
    call: &Call,
    mut mesh: PolyMesh,
    env: &HashMap<String, PolyMesh>,
) -> Result<PolyMesh, LangError> {
    match call.name.as_str() {
        "translate" | "at" => {
            let v = num_args(call)?;
            if v.len() != 3 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "translate expects 3 arguments (dx, dy, dz)"
                        .to_string(),
                });
            }
            mesh.translate(Vec3::new(v[0], v[1], v[2]));
            Ok(mesh)
        }
        "scale" => {
            let v = num_args(call)?;
            match v.as_slice() {
                [s] => mesh.scale(Vec3::splat(*s)),
                [x, y, z] => mesh.scale(Vec3::new(*x, *y, *z)),
                _ => {
                    return Err(LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message: "scale expects 1 or 3 arguments".to_string(),
                    });
                }
            }
            Ok(mesh)
        }
        "mirror" => {
            let axis = match call.args.as_slice() {
                [Arg::Num(n)] if *n == 0.0 || *n == 1.0 || *n == 2.0 => {
                    *n as usize
                }
                [Arg::Ident(s)] => match s.as_str() {
                    "x" => 0,
                    "y" => 1,
                    "z" => 2,
                    _ => {
                        return Err(LangError::Eval {
                            name: call.name.clone(),
                            line: call.line,
                            message: "mirror axis must be x, y, or z"
                                .to_string(),
                        });
                    }
                },
                _ => {
                    return Err(LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message: "mirror expects an axis".to_string(),
                    });
                }
            };
            mesh.mirror_axis(axis);
            Ok(mesh)
        }
        "array" => {
            let v = num_args(call)?;
            if v.len() != 4 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "array expects 4 arguments (count, dx, dy, dz)"
                        .to_string(),
                });
            }
            let count = v[0];
            if count < 1.0 || count.fract() != 0.0 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "array count must be a positive integer"
                        .to_string(),
                });
            }
            mesh.array_linear(count as usize, Vec3::new(v[1], v[2], v[3]));
            Ok(mesh)
        }
        "mat" => Ok(mesh),
        "rotate" => {
            if call.args.len() != 2 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "rotate expects (axis, degrees)".to_string(),
                });
            }
            let axis = match &call.args[0] {
                Arg::Num(n) if *n == 0.0 || *n == 1.0 || *n == 2.0 => {
                    *n as usize
                }
                Arg::Ident(s) => match s.as_str() {
                    "x" => 0,
                    "y" => 1,
                    "z" => 2,
                    _ => {
                        return Err(LangError::Eval {
                            name: call.name.clone(),
                            line: call.line,
                            message: "rotate axis must be x, y, or z"
                                .to_string(),
                        });
                    }
                },
                _ => {
                    return Err(LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message: "rotate expects an axis".to_string(),
                    });
                }
            };
            let degrees = match &call.args[1] {
                Arg::Num(n) => *n,
                _ => {
                    return Err(LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message: "rotate angle must be numeric".to_string(),
                    });
                }
            };
            mesh.rotate_axis(axis, degrees);
            Ok(mesh)
        }
        "cut" | "difference" => {
            let tool = eval_tool_arg(call, env)?;
            Ok(mesh.boolean(&tool, BoolOp::Difference, call.line as u32))
        }
        "union" | "add" => {
            let tool = eval_tool_arg(call, env)?;
            Ok(mesh.boolean(&tool, BoolOp::Union, call.line as u32))
        }
        "intersect" | "intersection" => {
            let tool = eval_tool_arg(call, env)?;
            Ok(mesh.boolean(&tool, BoolOp::Intersection, call.line as u32))
        }
        "extrude" => {
            if call.args.len() != 2 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "extrude expects (selector, depth)".to_string(),
                });
            }
            let selector =
                parse_selector(&call.args[0]).map_err(|message| {
                    LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message,
                    }
                })?;
            let depth = match &call.args[1] {
                Arg::Num(n) => *n,
                _ => {
                    return Err(LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message: "extrude depth must be numeric".to_string(),
                    });
                }
            };
            let faces = select_faces(&mesh, &selector);
            if faces.is_empty() {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "extrude selector matched no faces".to_string(),
                });
            }
            let direction = face_normal(&mesh, faces[0]);
            extrude_faces(
                &mut mesh,
                &faces,
                direction,
                depth,
                call.line as u32,
            );
            Ok(mesh)
        }
        "solidify" => {
            if call.args.len() != 1 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "solidify expects a thickness".to_string(),
                });
            }
            let thickness = match &call.args[0] {
                Arg::Num(n) => *n,
                _ => {
                    return Err(LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message: "solidify thickness must be numeric"
                            .to_string(),
                    });
                }
            };
            solidify_mesh(&mut mesh, thickness, false, call.line as u32);
            Ok(mesh)
        }
        "delete" | "remove" => {
            if call.args.len() != 1 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "delete expects a selector".to_string(),
                });
            }
            let selector =
                parse_selector(&call.args[0]).map_err(|message| {
                    LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message,
                    }
                })?;
            let faces = select_faces(&mesh, &selector);
            mesh.faces = mesh
                .faces
                .iter()
                .enumerate()
                .filter(|(i, _)| !faces.contains(i))
                .map(|(_, f)| f.clone())
                .collect();
            Ok(mesh)
        }
        "bevel" => {
            if call.args.len() != 2 {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "bevel expects (selector, width)".to_string(),
                });
            }
            let selector =
                parse_selector(&call.args[0]).map_err(|message| {
                    LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message,
                    }
                })?;
            let width = match &call.args[1] {
                Arg::Num(n) => *n,
                _ => {
                    return Err(LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message: "bevel width must be numeric".to_string(),
                    });
                }
            };
            let faces = select_faces(&mesh, &selector);
            if faces.is_empty() {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "bevel selector matched no faces".to_string(),
                });
            }
            bevel_faces(&mut mesh, &faces, width, call.line as u32);
            Ok(mesh)
        }
        "deform" | "subdiv" | "shell" | "loft" | "sweep" | "pattern_linear"
        | "pattern_radial" | "repair" | "decimate" => {
            Err(LangError::Unsupported {
                name: call.name.clone(),
                line: call.line,
            })
        }
        _ => Err(LangError::UnknownOp {
            name: call.name.clone(),
            line: call.line,
        }),
    }
}

fn eval_metric(
    call: &Call,
    env: &HashMap<String, PolyMesh>,
) -> Result<f64, LangError> {
    if call.args.len() != 1 {
        return Err(LangError::Eval {
            name: call.name.clone(),
            line: call.line,
            message: "metric expects a single part name".to_string(),
        });
    }
    let part_name = match &call.args[0] {
        Arg::Ident(name) => name,
        _ => {
            return Err(LangError::Eval {
                name: call.name.clone(),
                line: call.line,
                message: "metric argument must be a part name".to_string(),
            });
        }
    };
    let mesh = env.get(part_name).ok_or_else(|| LangError::UnknownVar {
        name: part_name.clone(),
        line: call.line,
    })?;
    match call.name.as_str() {
        "volume" => Ok(montrs_modeling::mesh_volume(mesh)),
        "faces" => Ok(mesh.faces.len() as f64),
        "verts" | "vertices" => Ok(mesh.verts.len() as f64),
        "size_x" | "size_y" | "size_z" => {
            let (min, max) =
                montrs_modeling::mesh_bounds(mesh).ok_or_else(|| {
                    LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message: "mesh has no vertices".to_string(),
                    }
                })?;
            let d = max - min;
            Ok(match call.name.as_str() {
                "size_x" => d.x,
                "size_y" => d.y,
                _ => d.z,
            })
        }
        _ => Err(LangError::UnknownOp {
            name: call.name.clone(),
            line: call.line,
        }),
    }
}

fn metric_arg(
    arg: &Arg,
    env: &HashMap<String, PolyMesh>,
    line: usize,
) -> Result<f64, LangError> {
    match arg {
        Arg::Num(n) => Ok(*n),
        Arg::Call(call) => eval_metric(call, env),
        _ => Err(LangError::Eval {
            name: "assert".to_string(),
            line,
            message: "expected metric or number".to_string(),
        }),
    }
}

fn compare_values(
    lhs: f64,
    rhs: f64,
    op: &str,
    line: usize,
) -> Result<bool, LangError> {
    const TOL: f64 = 1e-6;
    let ok = match op {
        "==" => (lhs - rhs).abs() <= TOL,
        "!=" => (lhs - rhs).abs() > TOL,
        "<" => lhs < rhs - TOL,
        "<=" => lhs <= rhs + TOL,
        ">" => lhs > rhs + TOL,
        ">=" => lhs >= rhs - TOL,
        _ => {
            return Err(syntax(line, format!("unknown comparison `{op}`")));
        }
    };
    Ok(ok)
}

fn eval_condition(
    stmt: &AssertStmt,
    env: &HashMap<String, PolyMesh>,
) -> Result<bool, LangError> {
    let lhs = metric_arg(&stmt.lhs, env, stmt.line)?;
    let rhs = metric_arg(&stmt.rhs, env, stmt.line)?;
    compare_values(lhs, rhs, &stmt.op, stmt.line)
}

fn eval_assert(
    stmt: &AssertStmt,
    env: &HashMap<String, PolyMesh>,
) -> Result<(), LangError> {
    let lhs = metric_arg(&stmt.lhs, env, stmt.line)?;
    let rhs = metric_arg(&stmt.rhs, env, stmt.line)?;
    if compare_values(lhs, rhs, &stmt.op, stmt.line)? {
        return Ok(());
    }
    let mut message = format!("{} {} {} failed", lhs, stmt.op, rhs);
    if let Some(custom) = &stmt.message {
        message.push_str(&format!(": {custom}"));
    }
    Err(LangError::Assertion {
        line: stmt.line,
        message,
    })
}

fn eval_bare_call(
    call: &Call,
    env: &HashMap<String, PolyMesh>,
    sections: &mut Vec<Section>,
) -> Result<(), LangError> {
    if call.name != "section" {
        return Err(LangError::UnknownOp {
            name: call.name.clone(),
            line: call.line,
        });
    }
    if call.args.len() < 2 || call.args.len() > 3 {
        return Err(LangError::Eval {
            name: call.name.clone(),
            line: call.line,
            message: "section expects (part, value[, axis])".to_string(),
        });
    }
    let part_name = match &call.args[0] {
        Arg::Ident(name) => name.clone(),
        _ => {
            return Err(LangError::Eval {
                name: call.name.clone(),
                line: call.line,
                message: "section part must be a variable name".to_string(),
            });
        }
    };
    let value = match &call.args[1] {
        Arg::Num(v) => *v,
        _ => {
            return Err(LangError::Eval {
                name: call.name.clone(),
                line: call.line,
                message: "section value must be numeric".to_string(),
            });
        }
    };
    let axis = if call.args.len() == 3 {
        match &call.args[2] {
            Arg::Num(n) if *n == 0.0 || *n == 1.0 || *n == 2.0 => *n as usize,
            Arg::Ident(s) => match s.as_str() {
                "x" => 0,
                "y" => 1,
                "z" => 2,
                _ => {
                    return Err(LangError::Eval {
                        name: call.name.clone(),
                        line: call.line,
                        message: "section axis must be x, y, z, 0, 1, or 2"
                            .to_string(),
                    });
                }
            },
            _ => {
                return Err(LangError::Eval {
                    name: call.name.clone(),
                    line: call.line,
                    message: "section axis must be x, y, z, 0, 1, or 2"
                        .to_string(),
                });
            }
        }
    } else {
        2
    };
    let mesh = env.get(&part_name).ok_or_else(|| LangError::UnknownVar {
        name: part_name.clone(),
        line: call.line,
    })?;
    let segments = montrs_modeling::section_plane(mesh, axis, value);
    sections.push(Section {
        part: part_name,
        axis,
        value,
        segments,
    });
    Ok(())
}

#[derive(Debug, Clone)]
struct SrcLine {
    line: usize,
    indent: usize,
    text: String,
}

fn parse_condition(cond: &str, line: usize) -> Result<AssertStmt, LangError> {
    let toks = lex(&format!("assert {cond}"), line)?;
    let mut parser = Parser { toks, pos: 0, line };
    match parser.parse_line()? {
        ParsedLine::Assert(stmt) => Ok(stmt),
        _ => Err(syntax(line, "invalid condition")),
    }
}

fn eval_line(
    line: &SrcLine,
    env: &mut HashMap<String, PolyMesh>,
    order: &mut Vec<String>,
    sections: &mut Vec<Section>,
) -> Result<(), LangError> {
    let toks = lex(&line.text, line.line)?;
    if toks.len() == 1 && toks[0] == Token::End {
        return Ok(());
    }
    let mut parser = Parser {
        toks,
        pos: 0,
        line: line.line,
    };
    match parser.parse_line()? {
        ParsedLine::Assign(stmt) => {
            let mut mesh = match stmt.head {
                Head::Var(name) => {
                    env.get(&name).cloned().ok_or(LangError::UnknownVar {
                        name,
                        line: line.line,
                    })?
                }
                Head::Call(call) => eval_primitive(&call)?,
            };
            for pipe in stmt.pipes {
                mesh = eval_op(&pipe, mesh, env)?;
            }
            if !order.contains(&stmt.name) {
                order.push(stmt.name.clone());
            }
            env.insert(stmt.name, mesh);
        }
        ParsedLine::Assert(stmt) => eval_assert(&stmt, env)?,
        ParsedLine::BareCall(call) => eval_bare_call(&call, env, sections)?,
    }
    Ok(())
}

fn run_lines(
    lines: &[SrcLine],
    env: &mut HashMap<String, PolyMesh>,
    order: &mut Vec<String>,
    sections: &mut Vec<Section>,
) -> Result<(), LangError> {
    let mut i = 0;
    while i < lines.len() {
        let cur = &lines[i];
        if cur.text.is_empty() || cur.text.starts_with('#') {
            i += 1;
            continue;
        }
        if let Some(rest) = cur.text.strip_prefix("if ") {
            let rest = rest.trim();
            let Some(cond_text) = rest.strip_suffix(':') else {
                return Err(syntax(cur.line, "if statement must end with `:`"));
            };
            let cond = parse_condition(cond_text.trim(), cur.line)?;
            let base = cur.indent;

            let mut then_end = i + 1;
            while then_end < lines.len() {
                let l = &lines[then_end];
                if l.text.is_empty() {
                    then_end += 1;
                    continue;
                }
                if l.indent <= base {
                    break;
                }
                then_end += 1;
            }

            let mut next = then_end;
            let mut else_range: Option<(usize, usize)> = None;
            if next < lines.len()
                && lines[next].indent == base
                && lines[next].text == "else:"
            {
                let mut else_end = next + 1;
                while else_end < lines.len() {
                    let l = &lines[else_end];
                    if l.text.is_empty() {
                        else_end += 1;
                        continue;
                    }
                    if l.indent <= base {
                        break;
                    }
                    else_end += 1;
                }
                else_range = Some((next + 1, else_end));
                next = else_end;
            }

            let holds = eval_condition(&cond, env)?;
            if holds {
                run_lines(&lines[i + 1..then_end], env, order, sections)?;
            } else if let Some((start, end)) = else_range {
                run_lines(&lines[start..end], env, order, sections)?;
            }
            i = next;
            continue;
        }
        eval_line(cur, env, order, sections)?;
        i += 1;
    }
    Ok(())
}

/// Evaluate a pipe-language script into named meshes.
pub fn eval(source: &str) -> Result<EvalResult, LangError> {
    let mut env: HashMap<String, PolyMesh> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut sections: Vec<Section> = Vec::new();
    let lines: Vec<SrcLine> = source
        .lines()
        .enumerate()
        .map(|(idx, raw)| SrcLine {
            line: idx + 1,
            indent: raw.chars().take_while(|c| *c == ' ').count(),
            text: raw.trim_start().to_string(),
        })
        .collect();
    run_lines(&lines, &mut env, &mut order, &mut sections)?;

    let parts: Vec<(String, PolyMesh)> = order
        .iter()
        .filter_map(|name| env.get(name).map(|m| (name.clone(), m.clone())))
        .collect();
    let last = parts.last().map(|(n, _)| n.clone()).unwrap_or_default();
    Ok(EvalResult {
        parts,
        last,
        sections,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_primitive_and_transform() {
        let result = eval("part = box(2, 4, 6) | translate(1, 2, 3)").unwrap();
        let mesh = result.last_mesh().unwrap();
        assert_eq!(mesh.verts.len(), 8);
        assert!(mesh.verts.contains(&Vec3::new(0.0, 0.0, 0.0)));
    }

    #[test]
    fn evaluates_reference_and_mirror() {
        let src = "a = tetra()\nb = a | mirror(x)\n";
        let result = eval(src).unwrap();
        assert_eq!(result.parts.len(), 2);
        let b = result.part("b").unwrap();
        assert_eq!(b.verts.len(), 4);
        assert!(b.verts.iter().any(|v| v.x < 0.0));
        assert!(b.verts.iter().any(|v| v.x >= 0.0));
    }

    #[test]
    fn array_op_and_comments() {
        let src = "# a box pattern\nrow = box(1, 1, 1) | array(3, 2, 0, 0)\n";
        let result = eval(src).unwrap();
        assert_eq!(result.last_mesh().unwrap().faces.len(), 18);
    }

    #[test]
    fn reports_unknown_operations() {
        let err = eval("p = box(1, 1, 1) | frobnicate(2)").unwrap_err();
        assert!(matches!(err, LangError::UnknownOp { .. }));
    }

    #[test]
    fn evaluates_boolean_cut() {
        let src = "part = box(2, 2, 2) | cut(box(1, 1, 4))";
        let result = eval(src).unwrap();
        let mesh = result.last_mesh().unwrap();
        let volume = montrs_modeling::mesh_volume(mesh);
        assert!((volume - 6.0).abs() < 1e-6);
    }

    #[test]
    fn evaluates_union_and_intersection() {
        let union =
            eval("a = box(2, 2, 2)\nu = a | union(box(1, 1, 1))").unwrap();
        let union_volume =
            montrs_modeling::mesh_volume(union.last_mesh().unwrap());
        assert!((union_volume - 8.0).abs() < 1e-6);

        let inter =
            eval("a = box(2, 2, 2)\ni = a | intersect(box(1, 1, 1))").unwrap();
        let inter_volume =
            montrs_modeling::mesh_volume(inter.last_mesh().unwrap());
        assert!((inter_volume - 1.0).abs() < 1e-6);
    }

    #[test]
    fn boolean_argument_must_be_primitive_call() {
        let err = eval("p = box(1, 1, 1) | cut(0.5)").unwrap_err();
        assert!(matches!(err, LangError::Eval { .. }));
    }

    #[test]
    fn reports_syntax_errors_with_line() {
        let err = eval("p = box(1, 1").unwrap_err();
        assert!(matches!(err, LangError::Syntax { line: 1, .. }));
    }

    #[test]
    fn evaluates_extrude_selector() {
        let result = eval("p = box(2, 2, 2) | extrude(top, 2)").unwrap();
        let mesh = result.last_mesh().unwrap();
        assert_eq!(mesh.verts.len(), 12);
        assert_eq!(mesh.faces.len(), 10);
        let volume = montrs_modeling::mesh_volume(mesh);
        assert!((volume - 16.0).abs() < 1e-6);
    }

    #[test]
    fn evaluates_solidify() {
        let result = eval("p = box(2, 2, 2) | solidify(0.2)").unwrap();
        let mesh = result.last_mesh().unwrap();
        assert_eq!(mesh.verts.len(), 16);
        assert_eq!(mesh.faces.len(), 12);
    }

    #[test]
    fn evaluates_delete_selector() {
        let result = eval("p = box(2, 2, 2) | delete(top)").unwrap();
        let mesh = result.last_mesh().unwrap();
        assert_eq!(mesh.faces.len(), 5);
    }

    #[test]
    fn evaluates_bevel_selector() {
        let result = eval("p = box(2, 2, 2) | bevel(top, 0.2)").unwrap();
        let mesh = result.last_mesh().unwrap();
        assert_eq!(mesh.verts.len(), 12);
        assert_eq!(mesh.faces.len(), 10);
    }

    #[test]
    fn assert_contracts_pass_and_fail() {
        let src = "p = box(2, 2, 2)\nassert volume(p) == 8\nassert size_x(p) \
                   >= 2\nassert faces(p) == 6";
        let result = eval(src).unwrap();
        assert_eq!(result.parts.len(), 1);

        let err =
            eval("p = box(2, 2, 2)\nassert volume(p) > 10, \"too small\"")
                .unwrap_err();
        match err {
            LangError::Assertion { line, message } => {
                assert_eq!(line, 2);
                assert!(message.contains("too small"));
            }
            other => panic!("expected assertion error, got {other:?}"),
        }
    }

    #[test]
    fn section_statement_collects_segments() {
        let src = "p = box(2, 2, 2)\nsection(p, 0.0)";
        let result = eval(src).unwrap();
        assert_eq!(result.sections.len(), 1);
        let sec = &result.sections[0];
        assert_eq!(sec.part, "p");
        assert_eq!(sec.axis, 2);
        assert!(!sec.segments.is_empty());
        assert!(
            sec.segments
                .iter()
                .all(|s| s[0].z.abs() < 1e-9 && s[1].z.abs() < 1e-9)
        );
    }

    #[test]
    fn conditional_blocks_select_branch() {
        let src = "p = box(2, 2, 2)\nif volume(p) == 8:\n    q = p | \
                   translate(5, 0, 0)\nelse:\n    q = p\n";
        let result = eval(src).unwrap();
        let q = result.part("q").unwrap();
        assert!(q.verts.iter().any(|v| v.x > 4.0));

        let src2 = "p = box(2, 2, 2)\nif volume(p) > 100:\n    q = p | \
                    translate(5, 0, 0)\nelse:\n    q = p\n";
        let result2 = eval(src2).unwrap();
        let q2 = result2.part("q").unwrap();
        assert!(q2.verts.iter().all(|v| v.x.abs() <= 1.0));
    }

    #[test]
    fn nested_conditionals_and_section_in_block() {
        let src = "p = box(2, 2, 2)\nif faces(p) == 6:\n    if size_x(p) == \
                   2:\n        section(p, 0.0)\n";
        let result = eval(src).unwrap();
        assert_eq!(result.sections.len(), 1);
    }

    #[test]
    fn if_without_colon_is_syntax_error() {
        let err = eval("p = box(2, 2, 2)\nif volume(p) == 8\n").unwrap_err();
        assert!(matches!(err, LangError::Syntax { line: 2, .. }));
    }

    #[test]
    fn evaluates_variable_tool_and_rotate() {
        let src = "tool = box(1, 1, 4)\npart = box(2, 2, 2) | cut(tool)\nrot \
                   = cyl(0.5, 4, 12) | rotate(y, 90)\n";
        let result = eval(src).unwrap();
        let part = result.part("part").unwrap();
        assert!((montrs_modeling::mesh_volume(part) - 6.0).abs() < 1e-6);
        let rot = result.part("rot").unwrap();
        let (min, max) = montrs_modeling::mesh_bounds(rot).unwrap();
        assert!((max.x - 2.0).abs() < 1e-9);
        assert!((min.x + 2.0).abs() < 1e-9);
        assert!((max.z - 0.5).abs() < 1e-9);
        assert!((min.z + 0.5).abs() < 1e-9);
    }
}
