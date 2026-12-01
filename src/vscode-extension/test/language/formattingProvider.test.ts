import * as vscode from 'vscode';
import { formatRqDocument } from '../../src/language/formattingProvider';

const fmt = (text: string) => formatRqDocument(text, 4);

function makeDocument(text: string) {
    const lines = text.split('\n');
    return {
        lineCount: lines.length,
        lineAt: (i: number) => ({ text: lines[i] }),
        getText: () => text
    };
}

let provideDocumentFormattingEdits: Function;

beforeAll(() => {
    const calls = (vscode.languages.registerDocumentFormattingEditProvider as jest.Mock).mock.calls;
    provideDocumentFormattingEdits = calls[calls.length - 1][1].provideDocumentFormattingEdits;
});

describe('formatRqDocument', () => {
    describe('indentation', () => {
        test('indents rq statements inside ep block', () => {
            expect(fmt('ep api("url") {\nrq list();\n}')).toBe('ep api("url") {\n    rq list();\n}\n');
        });

        test('indents auth block body', () => {
            expect(fmt('auth bearer(auth_type.bearer) {\ntoken: "xxx",\n}')).toBe('auth bearer(auth_type.bearer) {\n    token: "xxx",\n}\n');
        });

        test('indents env block body', () => {
            expect(fmt('env local {\nbase_url: "http://localhost",\n}')).toBe('env local {\n    base_url: "http://localhost",\n}\n');
        });

        test('corrects over-indented top-level line', () => {
            expect(fmt('    rq get("url");\n')).toBe('rq get("url");\n');
        });

        test('corrects under-indented line inside block', () => {
            expect(fmt('ep api("url") {\nrq list();\n}')).toBe('ep api("url") {\n    rq list();\n}\n');
        });

        test('respects custom tab size', () => {
            expect(formatRqDocument('ep api("url") {\nrq list();\n}', 2)).toBe('ep api("url") {\n  rq list();\n}\n');
        });

        test('handles nested block inside ep', () => {
            expect(fmt('ep api("url") {\n[method(POST)]\nrq create();\n}')).toBe('ep api("url") {\n    [method(POST)]\n    rq create();\n}\n');
        });
    });

    describe('blank lines between top-level statements', () => {
        test('does not insert blank between consecutive rq statements', () => {
            expect(fmt('rq get("url");\nrq post("url");')).toBe('rq get("url");\nrq post("url");\n');
        });

        test('preserves existing blank between top-level statements', () => {
            expect(fmt('rq get("url");\n\nrq post("url");')).toBe('rq get("url");\n\nrq post("url");\n');
        });

        test('collapses multiple blank lines to one', () => {
            expect(fmt('rq get("url");\n\n\n\nrq post("url");')).toBe('rq get("url");\n\nrq post("url");\n');
        });

        test('does not insert blank between let group and rq', () => {
            expect(fmt('let base_url = "http://localhost";\nrq get("{{base_url}}/users");')).toBe('let base_url = "http://localhost";\nrq get("{{base_url}}/users");\n');
        });

        test('inserts blank after closing brace before next statement', () => {
            expect(fmt('ep api("url") {\nrq list();\n}\nrq other("url");')).toBe('ep api("url") {\n    rq list();\n}\n\nrq other("url");\n');
        });

        test('does not insert blank before comment that precedes a statement', () => {
            expect(fmt('rq get("url");\n// comment\nrq post("url");')).toBe('rq get("url");\n// comment\nrq post("url");\n');
        });
    });

    describe('sticky pairs (no blank inserted)', () => {
        test('does not insert blank between attribute and rq', () => {
            expect(fmt('[method(POST)]\nrq create("url");')).toBe('[method(POST)]\nrq create("url");\n');
        });

        test('does not insert blank between consecutive attributes', () => {
            expect(fmt('[method(POST)]\n[auth("bearer")]\nrq create("url");')).toBe('[method(POST)]\n[auth("bearer")]\nrq create("url");\n');
        });

        test('does not insert blank between ui.color attribute and env', () => {
            expect(fmt('[ui.color(red)]\nenv production {\n    host: "x",\n}')).toBe('[ui.color(red)]\nenv production {\n    host: "x",\n}\n');
        });

        test('does not insert blank between comment and following rq', () => {
            expect(fmt('// comment\nrq get("url");')).toBe('// comment\nrq get("url");\n');
        });

        test('preserves no blank between consecutive let statements when user wrote none', () => {
            expect(fmt('let base_url = "http://localhost";\nlet headers = ["Accept": "application/json"];')).toBe('let base_url = "http://localhost";\nlet headers = ["Accept": "application/json"];\n');
        });

        test('preserves blank between consecutive let statements when user wrote one', () => {
            expect(fmt('let base_url = "http://localhost";\n\nlet headers = ["Accept": "application/json"];')).toBe('let base_url = "http://localhost";\n\nlet headers = ["Accept": "application/json"];\n');
        });

        test('does not insert blank between consecutive import statements', () => {
            expect(fmt('import "shared";\nimport "auth";')).toBe('import "shared";\nimport "auth";\n');
        });

        test('does not insert blank before closing brace', () => {
            expect(fmt('ep api("url") {\n    rq list();\n}')).toBe('ep api("url") {\n    rq list();\n}\n');
        });
    });

    describe('blank line cleanup', () => {
        test('removes leading blank lines', () => {
            expect(fmt('\n\nrq get("url");')).toBe('rq get("url");\n');
        });

        test('removes trailing blank lines', () => {
            expect(fmt('rq get("url");\n\n\n')).toBe('rq get("url");\n');
        });

        test('preserves blank lines inside ep block', () => {
            expect(fmt('ep api("url") {\nrq list();\n\nrq get();\n}')).toBe('ep api("url") {\n    rq list();\n\n    rq get();\n}\n');
        });

        test('collapses multiple blanks inside block to one', () => {
            expect(fmt('ep api("url") {\nrq list();\n\n\nrq get();\n}')).toBe('ep api("url") {\n    rq list();\n\n    rq get();\n}\n');
        });
    });

    describe('multi-line array literals', () => {
        test('indents entries in multi-line array', () => {
            expect(fmt('let x = [\n"Accept": ""\n];')).toBe('let x = [\n    "Accept": ""\n];\n');
        });

        test('indents multiple entries in multi-line array', () => {
            expect(fmt('let x = [\n"Accept": "application/json",\n"Content-Type": "text/plain"\n];')).toBe('let x = [\n    "Accept": "application/json",\n    "Content-Type": "text/plain"\n];\n');
        });

        test('does not indent single-line array', () => {
            expect(fmt('let x = ["Accept": "application/json"];')).toBe('let x = ["Accept": "application/json"];\n');
        });

        test('does not insert blank before ]', () => {
            expect(fmt('let x = [\n"Accept": ""\n];')).not.toContain('\n\n');
        });

        test('moves inline content after $[ opener to next line', () => {
            expect(fmt('let h = $[    "Accept": "pp"\n];')).toBe('let h = $[\n    "Accept": "pp"\n];\n');
        });

        test('splits multiple inline entries after $[ opener onto individual lines', () => {
            expect(fmt('let h = $[    "Accept": "pp", "Content-Type": "text/plain"\n];')).toBe('let h = $[\n    "Accept": "pp",\n    "Content-Type": "text/plain"\n];\n');
        });

        test('splits ]; onto its own line when attached to last entry', () => {
            expect(fmt('let x = [\n    "Accept": "",\n    "pepito": ""];')).toBe('let x = [\n    "Accept": "",\n    "pepito": ""\n];\n');
        });

        test('splits multiple entries on same line onto individual lines', () => {
            expect(fmt('let x = [\n    "Accept": "", "pepito": "",\n    "Content-Type": ""\n];')).toBe('let x = [\n    "Accept": "",\n    "pepito": "",\n    "Content-Type": ""\n];\n');
        });

        test('joins ] and ); when on separate lines inside rq call', () => {
            expect(fmt('ep ep_name() {\n    rq my("", [\n        "hello": "",\n        "h": ""\n    ]\n    );\n}')).toBe('ep ep_name() {\n    rq my("", [\n        "hello": "",\n        "h": ""\n    ]);\n}\n');
        });

        test('keeps ], together when comma immediately follows ]', () => {
            expect(fmt('ep ep_name() {\n    rq my("", [\n        "h": ""\n    ],\n    "");\n}')).toBe('ep ep_name() {\n    rq my("", [\n        "h": ""\n    ],\n    "");\n}\n');
        });

        test('joins ] and ); when second array argument opens on its own line', () => {
            const input = 'rq a(url: "x", headers: $[\n"a": "b"\n], body: $[\n"c": "d"\n]);\nrq b();';
            expect(fmt(input)).toContain('    "c": "d"\n]);\nrq b();\n');
        });

        test('correctly indents statement after rq call with joined ]) closer', () => {
            const input = 'ep ep_name() {\n    rq my("", [\n        "h": "v"\n    ]\n    );\n    rq other();\n}';
            const expected = 'ep ep_name() {\n    rq my("", [\n        "h": "v"\n    ]);\n    rq other();\n}\n';
            expect(fmt(input)).toBe(expected);
        });

        test('does not split on comma inside single-quoted array entry', () => {
            expect(fmt('let x = [\n    \'a,b\': ""\n];')).toBe('let x = [\n    \'a,b\': ""\n];\n');
        });
    });

    describe('brace splitting', () => {
        test('splits content after { onto new line', () => {
            expect(fmt('ep api("url") {rq list();\n}')).toBe('ep api("url") {\n    rq list();\n}\n');
        });

        test('splits content before } onto previous line', () => {
            expect(fmt('ep api("url") {\nrq list();}')).toBe('ep api("url") {\n    rq list();\n}\n');
        });

        test('formats block entirely on one line', () => {
            expect(fmt('ep api("url") {rq list();}')).toBe('ep api("url") {\n    rq list();\n}\n');
        });

        test('does not split { inside string', () => {
            expect(fmt('let s = "a{b}";')).toBe('let s = "a{b}";\n');
        });

        test('does not split { or } inside string containing escaped quotes', () => {
            expect(fmt('let s = "a\\"b{c}d\\"e";')).toBe('let s = "a\\"b{c}d\\"e";\n');
        });

        test('does not split braces in escaped-quote JSON body string', () => {
            const line = String.raw`rq post(body: "\"{\"actions\":[{\"id\":\"read\"}],\"resource\":{\"id\":\"document:12345\"}}\"");`;
            expect(fmt(line)).toBe(line + '\n');
        });

        test('does not split ${ in json body', () => {
            expect(fmt('rq post("url", ${"key": "val"});')).toBe('rq post("url", ${"key": "val"});\n');
        });

        test('indents multi-line json body and keeps }; together', () => {
            expect(fmt('let s = ${\n"a":"",\n"b":""\n};')).toBe('let s = ${\n    "a": "",\n    "b": ""\n};\n');
        });

        test('keeps }, together when closing a nested json object', () => {
            expect(fmt('let s = ${\n"u": {\n"a": ""\n},\n"b": ""\n};')).toBe('let s = ${\n    "u": {\n        "a": ""\n    },\n    "b": ""\n};\n');
        });
    });

    describe('protected declarations', () => {
        test('collapses spacing in a protected declaration', () => {
            expect(fmt('protected   let  base_url  =   "http://x" ;')).toBe('protected let base_url = "http://x";\n');
        });

        test('keeps a protected declaration without a value', () => {
            expect(fmt('protected  let base_url ;')).toBe('protected let base_url;\n');
        });

        test('keeps runs of spaces after a keyword inside a string literal', () => {
            expect(fmt('rq get("http://h/?q=protected   area&let  x");')).toBe('rq get("http://h/?q=protected   area&let  x");\n');
        });

        test('is idempotent on protected declarations', () => {
            const once = fmt('protected let a;\nprotected   let b =  "x";\nlet c = "y";');
            expect(fmt(once)).toBe(once);
        });
    });

    describe('semicolon splitting', () => {
        test('splits two statements on the same line', () => {
            expect(fmt('rq get("url"); rq post("url");')).toBe('rq get("url");\nrq post("url");\n');
        });

        test('splits three statements on the same line', () => {
            expect(fmt('rq a("url"); rq b("url"); rq c("url");')).toBe('rq a("url");\nrq b("url");\nrq c("url");\n');
        });

        test('does not split ; inside string', () => {
            expect(fmt('let s = "a;b";')).toBe('let s = "a;b";\n');
        });
    });

    describe('trailing whitespace', () => {
        test('removes trailing spaces from lines', () => {
            expect(fmt('rq get("url");   \n')).toBe('rq get("url");\n');
        });

        test('removes trailing tabs from lines', () => {
            expect(fmt('rq get("url");\t\n')).toBe('rq get("url");\n');
        });
    });

    describe('trailing newline', () => {
        test('adds newline at end of file if missing', () => {
            expect(fmt('rq get("url");')).toBe('rq get("url");\n');
        });

        test('does not add extra newline when already present', () => {
            expect(fmt('rq get("url");\n')).toBe('rq get("url");\n');
        });
    });

    describe('spacing fixes', () => {
        test('removes space before ( in rq declaration', () => {
            expect(fmt('rq get ("url");')).toBe('rq get("url");\n');
        });

        test('normalizes multiple spaces before ( in rq declaration', () => {
            expect(fmt('rq rq_name    ("url");')).toBe('rq rq_name("url");\n');
        });

        test('removes space before ( in ep declaration', () => {
            expect(fmt('ep api ("url") {')).toBe('ep api("url") {\n');
        });

        test('removes space before ( in auth declaration', () => {
            expect(fmt('auth bearer (auth_type.bearer) {')).toBe('auth bearer(auth_type.bearer) {\n');
        });

        test('does not add space before ( in attribute', () => {
            expect(fmt('[method(POST)]')).toBe('[method(POST)]\n');
        });

        test('adds space before { in ep declaration', () => {
            expect(fmt('ep api("url"){')).toBe('ep api("url") {\n');
        });

        test('normalizes multiple spaces before { in ep declaration', () => {
            expect(fmt('ep api("url")   {')).toBe('ep api("url") {\n');
        });

        test('adds space before { in env declaration', () => {
            expect(fmt('env local{')).toBe('env local {\n');
        });

        test('joins { on its own line to previous line', () => {
            expect(fmt('ep api("url")\n{\nrq list();\n}')).toBe('ep api("url") {\n    rq list();\n}\n');
        });

        test('removes space before ;', () => {
            expect(fmt('rq get("url") ;')).toBe('rq get("url");\n');
        });

        test('removes multiple spaces before ;', () => {
            expect(fmt('rq get("url")   ;')).toBe('rq get("url");\n');
        });

        test('adds space after : in named parameter', () => {
            expect(fmt('rq post(body:"");')).toBe('rq post(body: "");\n');
        });

        test('normalizes extra space after : in named parameter', () => {
            expect(fmt('rq post(body:   "");')).toBe('rq post(body: "");\n');
        });

        test('adds space after : for bracket value', () => {
            expect(fmt('rq get(headers:[]);')).toBe('rq get(headers: []);\n');
        });

        test('does not alter : inside string value', () => {
            expect(fmt('let url = "http://example.com";')).toBe('let url = "http://example.com";\n');
        });

        test('does not alter port number after :', () => {
            expect(fmt('let url = "http://localhost:8080";')).toBe('let url = "http://localhost:8080";\n');
        });

        test('does not alter : inside quoted string content', () => {
            expect(fmt('let query = "category:books";')).toBe('let query = "category:books";\n');
        });

        test('adds space after , between arguments', () => {
            expect(fmt('rq post("url","body");')).toBe('rq post("url", "body");\n');
        });

        test('adds space after , in named args following string', () => {
            expect(fmt('rq post("url",body:"");')).toBe('rq post("url", body: "");\n');
        });

        test('does not alter , inside string', () => {
            expect(fmt('let s = "a,b,c";')).toBe('let s = "a,b,c";\n');
        });

        test('fixes colon spacing in header key-value pair', () => {
            expect(fmt('rq get("url", ["Content-Type":"application/json"]);')).toBe('rq get("url", ["Content-Type": "application/json"]);\n');
        });

        test('normalizes extra space before colon in header', () => {
            expect(fmt('rq get("url", ["Content-Type"  :  "application/json"]);')).toBe('rq get("url", ["Content-Type": "application/json"]);\n');
        });

        test('fixes missing space after comma between header entries', () => {
            expect(fmt('rq get("url", ["Accept": "application/json","Content-Type": "text/plain"]);')).toBe('rq get("url", ["Accept": "application/json", "Content-Type": "text/plain"]);\n');
        });

        test('does not alter already correct spacing', () => {
            expect(fmt('rq get("url", ["Content-Type": "application/json"]);\n')).toBe('rq get("url", ["Content-Type": "application/json"]);\n');
        });

        test('adds space after comma following identifier in ep named params', () => {
            expect(fmt('ep my_ep1(url: local_url,headers: my_header, qs: qs) {\n}')).toBe('ep my_ep1(url: local_url, headers: my_header, qs: qs) {\n}\n');
        });

        test('adds space after comma following identifier in rq named params', () => {
            expect(fmt('rq patch(url: widget_id,body: io.read_file("f.json"));')).toBe('rq patch(url: widget_id, body: io.read_file("f.json"));\n');
        });

        test('does not alter comma inside string when identifiers precede other commas', () => {
            expect(fmt('ep my_ep(url: base_url,qs: "a,b") {\n}')).toBe('ep my_ep(url: base_url, qs: "a,b") {\n}\n');
        });

        test('collapses multiple spaces after keyword to one', () => {
            expect(fmt('import    "_shared";')).toBe('import "_shared";\n');
        });

        test('collapses multiple spaces after rq keyword', () => {
            expect(fmt('rq    get("url");')).toBe('rq get("url");\n');
        });

        test('collapses multiple spaces after let keyword', () => {
            expect(fmt('let    base_url = "http://localhost";')).toBe('let base_url = "http://localhost";\n');
        });

        test('adds spaces around = in let assignment', () => {
            expect(fmt('let a="";')).toBe('let a = "";\n');
        });

        test('normalizes extra spaces around = in let assignment', () => {
            expect(fmt('let a  =  "";')).toBe('let a = "";\n');
        });

        test('does not alter = inside string value of let', () => {
            expect(fmt('let url="http://example.com?key=value";')).toBe('let url = "http://example.com?key=value";\n');
        });
    });

    describe('multiline call normalization', () => {
        test('normalizes multiline rq call with params on continuation lines', () => {
            const input = [
                'rq check_access(url: "http://localhost:8080",',
                'headers: $["Content-Type": "application/json"],',
                'body: "value");',
            ].join('\n');
            const expected = [
                'rq check_access(',
                '    url: "http://localhost:8080",',
                '    headers: $["Content-Type": "application/json"],',
                '    body: "value"',
                ');',
                '',
            ].join('\n');
            expect(fmt(input)).toBe(expected);
        });

        test('normalizes multiline rq with escaped-quote JSON body', () => {
            const line = String.raw`rq check_access(url: "http://localhost:8080",`;
            const line2 = String.raw`headers: $["Content-Type": "application/json"],`;
            const line3 = String.raw`body: "\"{\"actions\":[{\"id\":\"read\"}],\"resource\":{\"id\":\"document:12345\"}}\"");`;
            const input = [line, line2, line3].join('\n');
            const bodyVal = String.raw`"\"{\"actions\":[{\"id\":\"read\"}],\"resource\":{\"id\":\"document:12345\"}}\""`;
            const expected = [
                'rq check_access(',
                '    url: "http://localhost:8080",',
                '    headers: $["Content-Type": "application/json"],',
                `    body: ${bodyVal}`,
                ');',
                '',
            ].join('\n');
            expect(fmt(input)).toBe(expected);
        });

        test('is idempotent on already-normalized multiline call', () => {
            const input = 'rq check_access(\n    url: "http://localhost:8080",\n    body: "value"\n);\n';
            expect(fmt(input)).toBe(input);
        });

        test('normalizes multiline ep declaration', () => {
            const input = 'ep my_ep(url: base_url,\nheaders: my_headers) {\nrq list();\n}';
            const expected = 'ep my_ep(\n    url: base_url,\n    headers: my_headers\n) {\n    rq list();\n}\n';
            expect(fmt(input)).toBe(expected);
        });

        test('normalizes multiline rq nested inside ep', () => {
            const input = 'ep my_ep() {\nrq post(url: "http://example.com",\nbody: "");\n}';
            const expected = 'ep my_ep() {\n    rq post(\n        url: "http://example.com",\n        body: ""\n    );\n}\n';
            expect(fmt(input)).toBe(expected);
        });

        test('does not reformat rq with multiline array argument', () => {
            const input = 'ep ep_name() {\n    rq my("", [\n        "hello": "",\n        "h": ""\n    ]\n    );\n}';
            const expected = 'ep ep_name() {\n    rq my("", [\n        "hello": "",\n        "h": ""\n    ]);\n}\n';
            expect(fmt(input)).toBe(expected);
        });

        test('keeps multiline array argument multiline in multiline rq call', () => {
            const input = [
                'rq post_user(',
                '    url: "",',
                '    headers: $[ ',
                '        "Content-Type": "json", ',
                '        "Accept": "json" ',
                '        ],',
                '    body: ${"name": "Alice"}',
                ');',
            ].join('\n');
            const expected = [
                'rq post_user(',
                '    url: "",',
                '    headers: $[',
                '        "Content-Type": "json",',
                '        "Accept": "json"',
                '    ],',
                '    body: ${"name": "Alice"}',
                ');',
                '',
            ].join('\n');
            expect(fmt(input)).toBe(expected);
        });

        test('moves ] attached to last entry of multiline array argument onto its own line', () => {
            const input = 'rq post_user(\nurl: base,\nheaders: $[\n"Content-Type": "json",\n"Accept": "json" ],\nbody: ${"name": "Alice"}\n);';
            const expected = 'rq post_user(\n    url: base,\n    headers: $[\n        "Content-Type": "json",\n        "Accept": "json"\n    ],\n    body: ${"name": "Alice"}\n);\n';
            expect(fmt(input)).toBe(expected);
        });

        test('collapses repeated spaces inside single-line array argument', () => {
            const input = 'rq post_user(\n    url: "base",\n    headers: $[        "Content-Type": "json",        "Accept": "json"    ],\n    body: ${"name": "Alice"}\n);\n';
            const expected = 'rq post_user(\n    url: "base",\n    headers: $[ "Content-Type": "json", "Accept": "json" ],\n    body: ${"name": "Alice"}\n);\n';
            expect(fmt(input)).toBe(expected);
        });

        test('does not collapse repeated spaces inside string in array argument', () => {
            const input = 'rq post_user(\n    url: "base",\n    headers: $[    "X-Pad": "a    b"  ],\n    body: ""\n);\n';
            const expected = 'rq post_user(\n    url: "base",\n    headers: $[ "X-Pad": "a    b" ],\n    body: ""\n);\n';
            expect(fmt(input)).toBe(expected);
        });

        test('keeps multiline json argument multiline in multiline rq call', () => {
            const input = 'rq post_user(\n    url: "base",\n    body: ${ \n        "name": \n        "Alice" \n    }\n);';
            const expected = 'rq post_user(\n    url: "base",\n    body: ${\n        "name": "Alice"\n    }\n);\n';
            expect(fmt(input)).toBe(expected);
        });

        test('is idempotent on nested multiline json argument followed by another statement', () => {
            const input = 'rq post_user(\n    url: "base",\n    body: ${\n        "user": {\n            "name": "Alice"\n        },\n        "tags": ["a", "b"]\n    }\n);\nrq other();\n';
            expect(fmt(input)).toBe(input);
        });

        test('is idempotent on multiline rq call with multiline array argument', () => {
            const input = 'rq post_user(\n    url: "",\n    headers: $[\n        "Accept": "json"\n    ],\n    body: ""\n);\n';
            expect(fmt(input)).toBe(input);
        });

        test('keeps ) on its own line when multiline array is the last argument', () => {
            const input = 'rq post_user(\n    url: "",\n    headers: $[\n        "Accept": "json"\n    ]\n);\nrq other();\n';
            expect(fmt(input)).toBe(input);
        });

        test('splits entries of multiline array argument opened inline', () => {
            const input = 'rq post_user(url: "",\nheaders: $["Content-Type": "json",\n"Accept": "json"]);';
            const expected = 'rq post_user(\n    url: "",\n    headers: $[\n        "Content-Type": "json",\n        "Accept": "json"\n    ]\n);\n';
            expect(fmt(input)).toBe(expected);
        });

        test('does not collapse multiline string literal into single line', () => {
            const input = 'rq post(\n    body: "line1\nline2",\n    other: ""\n);';
            const result = fmt(input);
            expect(result).not.toContain('"line1 line2"');
            expect(result).toContain('"line1\n');
        });
    });

    describe('multiline artifact indentation', () => {
        test('indents params in multiline rq call', () => {
            expect(fmt('rq post(\nurl: "http://example.com",\nbody: ""\n);')).toBe('rq post(\n    url: "http://example.com",\n    body: ""\n);\n');
        });

        test('indents params in multiline ep declaration', () => {
            expect(fmt('ep my_ep(\nurl: base_url,\nheaders: my_headers\n) {\nrq list();\n}')).toBe('ep my_ep(\n    url: base_url,\n    headers: my_headers\n) {\n    rq list();\n}\n');
        });

        test('indents params in multiline auth declaration', () => {
            expect(fmt('auth bearer(\ntoken: "xxx"\n) {\nclient_id: "id",\n}')).toBe('auth bearer(\n    token: "xxx"\n) {\n    client_id: "id",\n}\n');
        });

        test('indents nested multiline rq call inside ep', () => {
            expect(fmt('ep my_ep() {\nrq post(\nurl: "...",\nbody: ""\n);\n}')).toBe('ep my_ep() {\n    rq post(\n        url: "...",\n        body: ""\n    );\n}\n');
        });

        test('does not indent params in single-line call', () => {
            expect(fmt('rq post(url: "http://example.com", body: "");')).toBe('rq post(url: "http://example.com", body: "");\n');
        });

        test('respects custom tab size for multiline params', () => {
            expect(formatRqDocument('rq post(\nurl: "http://example.com"\n);', 2)).toBe('rq post(\n  url: "http://example.com"\n);\n');
        });
    });

    describe('comments', () => {
        test('preserves single-line comments at top level', () => {
            expect(fmt('// comment\nrq get("url");')).toBe('// comment\nrq get("url");\n');
        });

        test('does not insert spacing inside a line comment', () => {
            expect(fmt('rq a(url: "u"); // see localhost:8080\n')).toBe('rq a(url: "u");\n// see localhost:8080\n');
        });

        test('does not insert spacing inside a trailing block comment', () => {
            expect(fmt('rq a(url: "u"); /* TODO:fix */\n')).toBe('rq a(url: "u");\n/* TODO:fix */\n');
        });

        test('does not collapse spaces inside block comment opened mid-line', () => {
            expect(fmt('let x = "a" /* note\n   keep   these   spaces\n*/;')).toContain('keep   these   spaces');
        });

        test('still fixes spacing in the code before a comment', () => {
            expect(fmt('let  a  =  "x" ; // TODO:fix\n')).toBe('let a = "x";\n// TODO:fix\n');
        });

        test('indents block comment inside ep', () => {
            expect(fmt('ep api("url") {\n/* comment */\nrq list();\n}')).toBe('ep api("url") {\n    /* comment */\n    rq list();\n}\n');
        });
    });

    describe('multiline string literals', () => {
        test('keeps a multiline header value unindented', () => {
            const input = 'rq post(url: "u", headers: $["X-Multiline": "Line 1\nLine 2"]);';
            expect(fmt(input)).toContain('"X-Multiline": "Line 1\nLine 2"');
        });

        test('keeps a multiline body unindented inside an ep', () => {
            const input = 'ep api(url: "u") {\nrq post(url: "/p", body: "Line 1\nLine 2");\n}';
            expect(fmt(input)).toContain('body: "Line 1\nLine 2"');
        });

        test('keeps the original indentation inside a multiline string', () => {
            const input = 'let body = "Line 1\n        Line 2";';
            expect(fmt(input)).toBe('let body = "Line 1\n        Line 2";\n');
        });

        test('still indents the statement holding a multiline string', () => {
            const input = 'ep api(url: "u") {\nrq post(url: "/p", body: "a\nb");\n}';
            expect(fmt(input)).toBe('ep api(url: "u") {\n    rq post(url: "/p", body: "a\nb");\n}\n');
        });

        test('still protects a literal that follows an unterminated string', () => {
            const input = 'ep api(url: "u") {\nlet bad = \'oops\nrq b(url: "/b", body: "L1\nL2");\n}';
            expect(fmt(input)).toContain('body: "L1\nL2"');
        });

        test('leaves a document containing the placeholder marker alone', () => {
            const input = 'let a = "\u0000" + "L1\nL2";\n';
            expect(fmt(fmt(input))).toBe(fmt(input));
        });

        test('does not merge the following line into an unterminated string', () => {
            const input = 'rq test(\n    "http://localhost",\n    $["header": "unclosed]\n);\n';
            expect(fmt(input)).toBe('rq test(\n    "http://localhost",\n    $["header": "unclosed]\n);\n');
        });
    });

    describe('real-world documents', () => {
        test('formats a complete document', () => {
            const input = [
                'let base_url = "http://localhost:8080";',
                'let api_key = "secret";',
                '',
                '',
                'ep users("{{base_url}}/users", ["X-Api-Key":"{{api_key}}"]) {',
                'rq list();',
                'rq get();',
                '}',
                'auth bearer(auth_type.bearer) {',
                'token: "{{api_key}}",',
                '}',
            ].join('\n');

            const expected = [
                'let base_url = "http://localhost:8080";',
                'let api_key = "secret";',
                '',
                'ep users("{{base_url}}/users", ["X-Api-Key": "{{api_key}}"]) {',
                '    rq list();',
                '    rq get();',
                '}',
                '',
                'auth bearer(auth_type.bearer) {',
                '    token: "{{api_key}}",',
                '}',
                '',
            ].join('\n');

            expect(fmt(input)).toBe(expected);
        });

        test('formats rq with multiple named params', () => {
            expect(fmt('rq post(url:"http://example.com",body:"");')).toBe('rq post(url: "http://example.com", body: "");\n');
        });
    });
});

describe('formattingProvider', () => {
    test('registers document formatting provider for rq language', () => {
        const calls = (vscode.languages.registerDocumentFormattingEditProvider as jest.Mock).mock.calls;
        expect(calls.some(c => c[0] === 'rq')).toBe(true);
    });

    test('returns empty array when document is already formatted', () => {
        const text = 'rq get("url");\n';
        const doc = makeDocument(text);
        const result = provideDocumentFormattingEdits(doc, { tabSize: 4, insertSpaces: true });
        expect(result).toHaveLength(0);
    });

    test('returns a TextEdit replacing the full document when formatting is needed', () => {
        const text = 'rq get("url");\nrq post("url");';
        const doc = makeDocument(text);
        const result = provideDocumentFormattingEdits(doc, { tabSize: 4, insertSpaces: true });
        expect(result).toHaveLength(1);
        expect(result[0].newText).toBe('rq get("url");\nrq post("url");\n');
    });
});
