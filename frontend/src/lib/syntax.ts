// Code highlighting for the `code-block` (fenced Markdown blocks and the code Component): a small tokenizer that
// knows the comments, strings, keywords and constants of the languages agents write most. Any other language is
// left plain.

/** What a piece of code is, for its `syntax` colour; null is the rest, in `{colors.fg}`. */
export type Kind = "keyword" | "string" | "number" | "name" | "comment" | "punctuation" | null;
export type Token = { text: string; kind: Kind };

type Lang = {
  keywords: string;
  constants: string;
  /** Line comment starts. */
  line: string[];
  block?: [string, string];
  quotes: string;
  /** A capitalized word is a type name (not in the shell). */
  types?: boolean;
  /** Keywords match in any case (SQL). */
  anyCase?: boolean;
  /** Python's ''' and """ strings. */
  triple?: boolean;
  /** The shell: `#` starts a comment only at a word's start (not in `$#`), and the `:` `/` `-` of commands and
   * paths stay plain. */
  shell?: boolean;
};

const C_LIKE = { line: ["//"], block: ["/*", "*/"] as [string, string], types: true };

const JS: Lang = {
  ...C_LIKE,
  keywords:
    "const let var function return if else for while do switch case default break continue new delete typeof instanceof in of class extends super this import export from as async await yield try catch finally throw interface type enum implements public private protected readonly static declare namespace keyof satisfies void",
  constants: "true false null undefined NaN Infinity",
  quotes: "\"'`",
};

const LANGS: Record<string, Lang> = {
  js: JS,
  rust: {
    ...C_LIKE,
    keywords: "as async await break const continue crate dyn else enum extern fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait type unsafe use where while",
    constants: "true false",
    quotes: "\"",
  },
  python: {
    keywords: "and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield match case self",
    constants: "True False None",
    line: ["#"],
    quotes: "\"'",
    types: true,
    triple: true,
  },
  shell: {
    keywords: "if then else elif fi for while until do done case esac in function return export local set unset source",
    constants: "true false",
    line: ["#"],
    quotes: "\"'",
    shell: true,
  },
  go: {
    ...C_LIKE,
    keywords: "break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var",
    constants: "true false nil iota",
    quotes: "\"'`",
  },
  swift: {
    ...C_LIKE,
    keywords: "actor any as associatedtype async await break case catch class continue default defer do else enum extension fileprivate for func guard if import in init inout internal is let mutating open private protocol public repeat return self Self some static struct subscript super switch throw throws try typealias var where while",
    constants: "true false nil",
    quotes: "\"",
  },
  json: { keywords: "", constants: "true false null", line: ["//"], quotes: "\"" },
  yaml: { keywords: "", constants: "true false null yes no on off", line: ["#"], quotes: "\"'" },
  sql: {
    keywords: "select from where and or not insert into values update set delete create table alter drop add column index join left right inner outer full cross on group by order having limit offset as is in like between distinct union all case when then else end primary key references default returning with exists asc desc",
    constants: "null true false",
    line: ["--"],
    block: ["/*", "*/"],
    quotes: "'\"",
    anyCase: true,
  },
};

/** Each name agents write a language as (`ts`, `TypeScript`, `bash`), and the language it is. */
const ALIASES: Record<string, string> = {
  js: "js", javascript: "js", jsx: "js", mjs: "js", cjs: "js", ts: "js", typescript: "js", tsx: "js",
  rs: "rust", rust: "rust",
  py: "python", python: "python",
  sh: "shell", bash: "shell", shell: "shell", zsh: "shell", console: "shell",
  go: "go", golang: "go",
  swift: "swift",
  json: "json", jsonc: "json",
  yaml: "yaml", yml: "yaml", toml: "yaml",
  sql: "sql", psql: "sql", postgres: "sql", sqlite: "sql",
};

const words = (s: string) => new Set(s.split(" ").filter(Boolean));
const KNOWN = new Map(Object.entries(LANGS).map(([k, l]) => [k, { l, keywords: words(l.keywords), constants: words(l.constants) }]));

const IDENT = /[A-Za-z_$][\w$]*/y;
const NUMBER = /(0x[\da-fA-F_]+|\d[\d_]*(\.\d+)?([eE][+-]?\d+)?)\w*/y;
const PUNCT = /[{}()[\];,.:<>=+\-*/%!&|^~?@]+/y;

/** A diff's lines: a removed line in `{colors.syntax-keyword}`, an added one in `{colors.syntax-string}`, a hunk's
 * head as a comment, and the lines around them plain. */
function diffTokens(code: string): Token[] {
  return code.split(/(?<=\n)/).map((line) => ({
    text: line,
    kind: line.startsWith("@@") ? "comment" : line.startsWith("-") ? "keyword" : line.startsWith("+") ? "string" : null,
  }));
}

/** `code` cut into coloured pieces, or null when `language` is one it doesn't know (the code stays plain). */
export function highlight(code: string, language?: string): Token[] | null {
  if (["diff", "patch"].includes((language ?? "").trim().toLowerCase())) return diffTokens(code);
  const known = KNOWN.get(ALIASES[(language ?? "").trim().toLowerCase()] ?? "");
  if (!known) return null;
  const { l, keywords, constants } = known;
  const out: Token[] = [];
  const push = (text: string, kind: Kind) => {
    const last = out[out.length - 1];
    if (last && last.kind === kind) last.text += text;
    else out.push({ text, kind });
  };
  let i = 0;
  const at = (re: RegExp) => ((re.lastIndex = i), re.exec(code)?.[0]);
  while (i < code.length) {
    const ch = code[i];
    const prev = code[i - 1];
    const line = l.line.find((s) => code.startsWith(s, i) && (!l.shell || !prev || /\s/.test(prev)));
    if (line) {
      const end = code.indexOf("\n", i);
      const stop = end < 0 ? code.length : end;
      push(code.slice(i, stop), "comment");
      i = stop;
      continue;
    }
    if (l.block && code.startsWith(l.block[0], i)) {
      const end = code.indexOf(l.block[1], i + l.block[0].length);
      const stop = end < 0 ? code.length : end + l.block[1].length;
      push(code.slice(i, stop), "comment");
      i = stop;
      continue;
    }
    if (l.quotes.includes(ch)) {
      const triple = l.triple && code.startsWith(ch.repeat(3), i) ? ch.repeat(3) : "";
      const close = triple || ch;
      let j = i + close.length;
      while (j < code.length && !code.startsWith(close, j)) {
        if (code[j] === "\\") j++;
        else if (code[j] === "\n" && !triple && ch !== "`") break;
        j++;
      }
      const stop = Math.min(code.length, code.startsWith(close, j) ? j + close.length : j);
      push(code.slice(i, stop), "string");
      i = stop;
      continue;
    }
    const isWordChar = !!prev && /[\w$]/.test(prev);
    const num = !isWordChar && /\d/.test(ch) && at(NUMBER);
    if (num) {
      push(num, "number");
      i += num.length;
      continue;
    }
    const word = !isWordChar && at(IDENT);
    if (word) {
      const w = l.anyCase ? word.toLowerCase() : word;
      const next = code.slice(i + word.length).match(/^\s*(.)/)?.[1];
      const kind: Kind = keywords.has(w) ? "keyword" : constants.has(w) ? "number" : next === "(" || (l.types && /^[A-Z]/.test(word)) ? "name" : null;
      push(word, kind);
      i += word.length;
      continue;
    }
    const punct = at(PUNCT);
    if (punct) {
      push(punct, l.shell ? null : "punctuation");
      i += punct.length;
      continue;
    }
    push(ch, null);
    i++;
  }
  return out;
}
