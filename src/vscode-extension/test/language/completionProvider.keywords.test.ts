jest.mock('../../src/rqClient');

import * as vscode from 'vscode';
import * as cliService from '../../src/rqClient';
import '../../src/language/completionProvider';
import { makeDocument } from './completionTestUtils';

let provideCompletionItems: Function;

beforeAll(() => {
    const calls = (vscode.languages.registerCompletionItemProvider as jest.Mock).mock.calls;
    provideCompletionItems = calls[calls.length - 1][1].provideCompletionItems;
});

beforeEach(() => {
    jest.clearAllMocks();
    (vscode.workspace.findFiles as jest.Mock).mockResolvedValue([]);
    (vscode.workspace.textDocuments as any) = [];
    (vscode.workspace.getWorkspaceFolder as jest.Mock).mockReturnValue(undefined);
    (cliService.listEndpoints as jest.Mock).mockResolvedValue([]);
    (cliService.listVariables as jest.Mock).mockResolvedValue([]);
    (cliService.listAuthConfigs as jest.Mock).mockResolvedValue([]);
});

describe('top-level keyword completion', () => {
    test('does not auto-suggest snippets on a blank line when triggered by Enter key', async () => {
        const doc = makeDocument(['']);
        const position = new vscode.Position(0, 0);
        const context = { triggerKind: vscode.CompletionTriggerKind.TriggerCharacter };

        const items = await provideCompletionItems(doc, position, undefined, context);

        expect(items).toBeUndefined();
    });

    test('suggests all top-level snippets on blank line with manual invoke (Ctrl+Space)', async () => {
        const doc = makeDocument(['']);
        const position = new vscode.Position(0, 0);
        const context = { triggerKind: vscode.CompletionTriggerKind.Invoke };

        const items = await provideCompletionItems(doc, position, undefined, context);

        expect(items?.find((i: any) => i.label === 'rq')).toBeDefined();
        expect(items?.find((i: any) => i.label === 'rq …')).toBeDefined();
        expect(items?.find((i: any) => i.label === 'ep')).toBeDefined();
        expect(items?.find((i: any) => i.label === 'ep …')).toBeDefined();
        expect(items?.find((i: any) => i.label === 'env')).toBeDefined();
        expect(items?.find((i: any) => i.label === 'env …')).toBeDefined();
        expect(items?.find((i: any) => i.label === 'auth bearer')).toBeDefined();
        expect(items?.find((i: any) => i.label === 'auth …')).toBeUndefined();
    });

    test('suggests top-level snippets when typing a partial keyword', async () => {
        const doc = makeDocument(['r']);
        const position = new vscode.Position(0, 1);

        const items = await provideCompletionItems(doc, position);

        expect(items?.find((i: any) => i.label === 'rq')).toBeDefined();
        expect(items?.find((i: any) => i.label === 'rq …')).toBeDefined();
        expect(items?.find((i: any) => i.label === 'ep')).toBeDefined();
        expect(items?.find((i: any) => i.label === 'auth bearer')).toBeDefined();
    });

    test('suggests bearer auth snippet when typing auth keyword', async () => {
        const doc = makeDocument(['auth']);
        const position = new vscode.Position(0, 4);

        const items = await provideCompletionItems(doc, position);

        const bearer = items.find((i: any) => i.label === 'auth bearer');
        expect(bearer).toBeDefined();
        expect(bearer.detail).toBe('Auth block — Bearer Token');
        expect(bearer.insertText.value).toContain('auth_type.bearer');
        expect(bearer.insertText.value).toContain('token:');
    });

    test('suggests oauth2_client_credentials client_secret snippet when typing auth keyword', async () => {
        const doc = makeDocument(['auth']);
        const position = new vscode.Position(0, 4);

        const items = await provideCompletionItems(doc, position);

        const target = items.find((i: any) => i.label === 'auth oauth2_client_credentials (client_secret)');
        expect(target).toBeDefined();
        expect(target.detail).toBe('Auth block — OAuth2 Client Credentials (client secret)');
        expect(target.insertText.value).toContain('auth_type.oauth2_client_credentials');
        expect(target.insertText.value).toContain('client_secret:');
        expect(target.insertText.value).toContain('token_url:');
    });

    test('suggests oauth2_client_credentials cert_file snippet when typing auth keyword', async () => {
        const doc = makeDocument(['auth']);
        const position = new vscode.Position(0, 4);

        const items = await provideCompletionItems(doc, position);

        const target = items.find((i: any) => i.label === 'auth oauth2_client_credentials (cert_file)');
        expect(target).toBeDefined();
        expect(target.detail).toBe('Auth block — OAuth2 Client Credentials (certificate)');
        expect(target.insertText.value).toContain('auth_type.oauth2_client_credentials');
        expect(target.insertText.value).toContain('cert_file:');
        expect(target.insertText.value).toContain('token_url:');
    });

    test('suggests oauth2_authorization_code auth snippet when typing auth keyword', async () => {
        const doc = makeDocument(['auth']);
        const position = new vscode.Position(0, 4);

        const items = await provideCompletionItems(doc, position);

        const target = items.find((i: any) => i.label === 'auth oauth2_authorization_code');
        expect(target).toBeDefined();
        expect(target.detail).toBe('Auth block — OAuth2 Authorization Code with PKCE');
        expect(target.insertText.value).toContain('auth_type.oauth2_authorization_code');
        expect(target.insertText.value).toContain('client_id:');
        expect(target.insertText.value).toContain('authorization_url:');
        expect(target.insertText.value).toContain('token_url:');
        expect(target.insertText.value).toContain('redirect_uri:');
        expect(target.insertText.value).not.toContain('code_challenge_method:');
    });

    test('suggests oauth2_implicit auth snippet when typing auth keyword', async () => {
        const doc = makeDocument(['auth']);
        const position = new vscode.Position(0, 4);

        const items = await provideCompletionItems(doc, position);

        const target = items.find((i: any) => i.label === 'auth oauth2_implicit');
        expect(target).toBeDefined();
        expect(target.detail).toBe('Auth block — OAuth2 Implicit Flow');
        expect(target.insertText.value).toContain('auth_type.oauth2_implicit');
        expect(target.insertText.value).toContain('client_id:');
        expect(target.insertText.value).toContain('authorization_url:');
        expect(target.insertText.value).toContain('scope:');
    });

    test('bearer auth snippet references a variable instead of an empty token literal', async () => {
        const doc = makeDocument(['auth']);
        const position = new vscode.Position(0, 4);

        const items = await provideCompletionItems(doc, position);

        const target = items.find((i: any) => i.label === 'auth bearer');
        expect(target.insertText.value).toContain('token: ${2:api_token},');
    });

    test('auth snippets leave urls and scope empty', async () => {
        const doc = makeDocument(['auth']);
        const position = new vscode.Position(0, 4);

        const items = await provideCompletionItems(doc, position);

        const oauthSnippets = items.filter((i: any) => i.label.startsWith('auth oauth2') && i.insertText.value);
        expect(oauthSnippets.length).toBe(4);
        oauthSnippets.forEach((i: any) => {
            expect(i.insertText.value).not.toContain('example.com');
            expect(i.insertText.value).toMatch(/scope: "\$\{\d+:\}"/);
        });
    });

    test('auth oauth2_client_credentials (cert_file) snippet leaves cert_file empty', async () => {
        const doc = makeDocument(['auth']);
        const position = new vscode.Position(0, 4);

        const items = await provideCompletionItems(doc, position);

        const target = items.find((i: any) => i.label === 'auth oauth2_client_credentials (cert_file)');
        expect(target.insertText.value).toContain('cert_file: "${3:}",');
    });

    test('auth oauth2_authorization_code snippet keeps the localhost redirect_uri', async () => {
        const doc = makeDocument(['auth']);
        const position = new vscode.Position(0, 4);

        const items = await provideCompletionItems(doc, position);

        const target = items.find((i: any) => i.label === 'auth oauth2_authorization_code');
        expect(target.insertText.value).toContain('redirect_uri: "${5:http://localhost:8080/callback}",');
    });

    test('auth oauth2_implicit snippet asks for the redirect_uri', async () => {
        const doc = makeDocument(['auth']);
        const position = new vscode.Position(0, 4);

        const items = await provideCompletionItems(doc, position);

        const target = items.find((i: any) => i.label === 'auth oauth2_implicit');
        expect(target.insertText.value).toContain('redirect_uri: "${4:}",');
    });

    test('auth oauth2_authorization_code snippet documents sample urls', async () => {
        const doc = makeDocument(['auth']);
        const position = new vscode.Position(0, 4);

        const items = await provideCompletionItems(doc, position);

        const target = items.find((i: any) => i.label === 'auth oauth2_authorization_code');
        expect(target.documentation.value).toContain('authorization_url: "https://auth.example.com/oauth2/authorize",');
        expect(target.documentation.value).toContain('scope: "openid profile",');
    });

    test('suggests rq keyword item with Keyword kind when typing rq', async () => {
        const doc = makeDocument(['rq']);
        const position = new vscode.Position(0, 2);

        const items = await provideCompletionItems(doc, position);

        const kwItems = items.filter((i: any) => i.label === 'rq');
        const kw = kwItems.find((i: any) => i.kind === vscode.CompletionItemKind.Keyword);
        expect(kw).toBeDefined();
        expect(kw.insertText).toBe('rq ');
    });

    test('suggests rq snippet item with Module kind when typing rq', async () => {
        const doc = makeDocument(['rq']);
        const position = new vscode.Position(0, 2);

        const items = await provideCompletionItems(doc, position);

        const target = items.find((i: any) => i.label === 'rq …');
        expect(target).toBeDefined();
        expect(target.kind).toBe(vscode.CompletionItemKind.Module);
        expect(target.insertText.value).toBe('rq ${1:rq_name}("${2:}");$0');
    });

    test('rq snippet documents a sample url', async () => {
        const doc = makeDocument(['rq']);
        const position = new vscode.Position(0, 2);

        const items = await provideCompletionItems(doc, position);

        const target = items.find((i: any) => i.label === 'rq …');
        expect(target.documentation.value).toBe('**Example:**\n```rq\nrq rq_name("http://localhost:8080/path");\n```');
    });

    test('ep crud snippet documents tab stop references with their sample values', async () => {
        const doc = makeDocument(['ep']);
        const position = new vscode.Position(0, 2);

        const items = await provideCompletionItems(doc, position);

        const target = items.find((i: any) => i.label === 'ep crud');
        expect(target.documentation.value).toContain('ep resources("http://localhost:8080/resources") {');
        expect(target.documentation.value).toContain('rq get(resource_id);');
        expect(target.documentation.value).toContain('rq post(body: io.read_json("resources-post.json"));');
    });

    test('suggests ep snippet with a url placeholder when typing ep', async () => {
        const doc = makeDocument(['ep']);
        const position = new vscode.Position(0, 2);

        const items = await provideCompletionItems(doc, position);

        const target = items.find((i: any) => i.label === 'ep …');
        expect(target.insertText.value).toBe('ep ${1:ep_name}("${2:}") {\n\t$0\n}');
    });

    test('suggests env snippet with a trailing comma after the entry', async () => {
        const doc = makeDocument(['env']);
        const position = new vscode.Position(0, 3);

        const items = await provideCompletionItems(doc, position);

        const target = items.find((i: any) => i.label === 'env …');
        expect(target.insertText.value).toBe('env ${1:local} {\n\t${2:base_url}: "${3:}",\n}');
    });

    test('suggests ep crud snippet with separate name, url and path param placeholders', async () => {
        const doc = makeDocument(['ep']);
        const position = new vscode.Position(0, 2);

        const items = await provideCompletionItems(doc, position);

        const target = items.find((i: any) => i.label === 'ep crud');
        expect(target).toBeDefined();
        expect(target.kind).toBe(vscode.CompletionItemKind.Module);
        const val = target.insertText.value;
        expect(val).toContain('ep ${1:resources}("${2:}")');
        expect(val).toContain('[required(${3:resource_id})]');
        expect(val).not.toContain('let ');
    });

    test('ep crud snippet targets the path parameter on item-level requests', async () => {
        const doc = makeDocument(['ep']);
        const position = new vscode.Position(0, 2);

        const items = await provideCompletionItems(doc, position);

        const target = items.find((i: any) => i.label === 'ep crud');
        const val = target.insertText.value;
        expect(val).toContain('rq list();');
        expect(val).toContain('rq get($3);');
        expect(val).toContain('rq delete($3);');
        expect(val).toContain('rq post(body: io.read_json("$1-post.json"));');
        expect(val).toContain('rq put($3, body: io.read_json("$1-put.json"));');
        expect(val).toContain('rq patch($3, body: io.read_json("$1-patch.json"));');
    });

    test('suggests ep keyword item with Keyword kind when typing ep', async () => {
        const doc = makeDocument(['ep']);
        const position = new vscode.Position(0, 2);

        const items = await provideCompletionItems(doc, position);

        const kw = items.filter((i: any) => i.label === 'ep').find((i: any) => i.kind === vscode.CompletionItemKind.Keyword);
        expect(kw).toBeDefined();
    });

    test('suggests env keyword item with Keyword kind when typing env', async () => {
        const doc = makeDocument(['env']);
        const position = new vscode.Position(0, 3);

        const items = await provideCompletionItems(doc, position);

        const kw = items.filter((i: any) => i.label === 'env').find((i: any) => i.kind === vscode.CompletionItemKind.Keyword);
        expect(kw).toBeDefined();
    });

    test('suggests auth keyword item with Keyword kind when typing auth', async () => {
        const doc = makeDocument(['auth']);
        const position = new vscode.Position(0, 4);

        const items = await provideCompletionItems(doc, position);

        const kw = items.filter((i: any) => i.label === 'auth').find((i: any) => i.kind === vscode.CompletionItemKind.Keyword);
        expect(kw).toBeDefined();
        expect(kw.insertText).toBe('auth ');
    });

    test('suggests let keyword item with Keyword kind in top-level section', async () => {
        const doc = makeDocument(['l']);
        const position = new vscode.Position(0, 1);

        const items = await provideCompletionItems(doc, position);

        const kw = items.find((i: any) => i.label === 'let' && i.kind === vscode.CompletionItemKind.Keyword);
        expect(kw).toBeDefined();
    });

    test('suggests protected keyword item with Keyword kind in top-level section', async () => {
        const doc = makeDocument(['pro']);
        const position = new vscode.Position(0, 3);

        const items = await provideCompletionItems(doc, position);

        const kw = items.find((i: any) => i.label === 'protected' && i.kind === vscode.CompletionItemKind.Keyword);
        expect(kw).toBeDefined();
    });

    test('hides import keyword after a protected declaration', async () => {
        const doc = makeDocument(['protected let base_url;', 'im']);
        const position = new vscode.Position(1, 2);

        const items = await provideCompletionItems(doc, position);

        expect(items?.find((i: any) => i.label === 'import')).toBeUndefined();
    });

    test('suggests import keyword item with Keyword kind in top-level section', async () => {
        const doc = makeDocument(['im']);
        const position = new vscode.Position(0, 2);

        const items = await provideCompletionItems(doc, position);

        const kw = items.find((i: any) => i.label === 'import' && i.kind === vscode.CompletionItemKind.Keyword);
        expect(kw).toBeDefined();
    });

    test('all auth snippet variants have Module kind', async () => {
        const doc = makeDocument(['auth']);
        const position = new vscode.Position(0, 4);

        const items = await provideCompletionItems(doc, position);

        const snippetLabels = [
            'auth bearer',
            'auth oauth2_client_credentials (client_secret)',
            'auth oauth2_client_credentials (cert_file)',
            'auth oauth2_authorization_code',
            'auth oauth2_implicit'
        ];
        snippetLabels.forEach(label => {
            const item = items.find((i: any) => i.label === label);
            expect(item).toBeDefined();
            expect(item.kind).toBe(vscode.CompletionItemKind.Module);
        });
    });

    test('suggests import keyword at start of file', async () => {
        const doc = makeDocument(['']);
        const position = new vscode.Position(0, 0);

        const items = await provideCompletionItems(doc, position);

        expect(items?.find((i: any) => i.label === 'import')).toBeDefined();
    });

    test('suggests import keyword after another import', async () => {
        const lines = ['import "shared";', ''];
        const doc = makeDocument(lines);
        const position = new vscode.Position(1, 0);

        const items = await provideCompletionItems(doc, position);

        expect(items?.find((i: any) => i.label === 'import')).toBeDefined();
    });

    test('hides import keyword after let declaration', async () => {
        const lines = ['let base = "http://localhost";', ''];
        const doc = makeDocument(lines);
        const position = new vscode.Position(1, 0);

        const items = await provideCompletionItems(doc, position);

        expect(items?.find((i: any) => i.label === 'import')).toBeUndefined();
    });

    test('hides import keyword after rq statement', async () => {
        const lines = ['rq get("http://localhost");', ''];
        const doc = makeDocument(lines);
        const position = new vscode.Position(1, 0);

        const items = await provideCompletionItems(doc, position);

        expect(items?.find((i: any) => i.label === 'import')).toBeUndefined();
    });

    test('inside ep body suggests only rq keyword and snippet', async () => {
        const lines = ['ep api("http://localhost") {', '    '];
        const doc = makeDocument(lines);
        const position = new vscode.Position(1, lines[1].length);

        const items = await provideCompletionItems(doc, position);

        expect(items?.find((i: any) => i.label === 'rq')).toBeDefined();
        expect(items?.find((i: any) => i.label === 'rq …')).toBeDefined();
        expect(items?.find((i: any) => i.label === 'env')).toBeUndefined();
        expect(items?.find((i: any) => i.label === 'auth')).toBeUndefined();
        expect(items?.find((i: any) => i.label === 'ep')).toBeUndefined();
        expect(items?.find((i: any) => i.label === 'let')).toBeUndefined();
        expect(items?.find((i: any) => i.label === 'import')).toBeUndefined();
    });

    test('after ep body closes suggests all root-level keywords again', async () => {
        const lines = ['ep api("http://localhost") {', '  rq list();', '}', ''];
        const doc = makeDocument(lines);
        const position = new vscode.Position(3, 0);

        const items = await provideCompletionItems(doc, position);

        expect(items?.find((i: any) => i.label === 'env')).toBeDefined();
        expect(items?.find((i: any) => i.label === 'auth')).toBeDefined();
        expect(items?.find((i: any) => i.label === 'ep')).toBeDefined();
    });
});

describe('method attribute value completion', () => {
    test('suggests HTTP verbs when the value of an existing method attribute is deleted', async () => {
        const lines = ['[method()]', 'rq create("http://localhost/users");'];
        const doc = makeDocument(lines);
        const position = new vscode.Position(0, 8);

        const items = await provideCompletionItems(doc, position);

        expect(items.map((i: any) => i.label)).toEqual(['GET', 'POST', 'PUT', 'DELETE', 'PATCH', 'HEAD', 'OPTIONS']);
    });

    test('suggests HTTP verbs while a verb is partially typed', async () => {
        const lines = ['[method(PO)]'];
        const doc = makeDocument(lines);
        const position = new vscode.Position(0, 10);

        const items = await provideCompletionItems(doc, position);

        expect(items.find((i: any) => i.label === 'POST')).toBeDefined();
    });

    test('does not suggest HTTP verbs after the method attribute is closed', async () => {
        const lines = ['[method(GET)]', ''];
        const doc = makeDocument(lines);
        const position = new vscode.Position(1, 0);

        const items = await provideCompletionItems(doc, position);

        expect(items?.find((i: any) => i.label === 'GET')).toBeUndefined();
    });
});

describe('attribute completion', () => {
    test('suggests method, timeout, auth when [ typed at start of line', async () => {
        const doc = makeDocument(['[']);
        const position = new vscode.Position(0, 1);

        const items = await provideCompletionItems(doc, position);

        expect(items.find((i: any) => i.label === 'method')).toBeDefined();
        expect(items.find((i: any) => i.label === 'timeout')).toBeDefined();
        expect(items.find((i: any) => i.label === 'auth')).toBeDefined();
    });

    test('does not suggest attributes inside a header dict', async () => {
        const lines = ['let h = [', '    "'];
        const doc = makeDocument(lines);
        const position = new vscode.Position(1, 5);

        const items = await provideCompletionItems(doc, position);

        expect(items?.find((i: any) => i.label === 'method')).toBeUndefined();
    });

    test('method item uses snippet with HTTP verb choices', async () => {
        const doc = makeDocument(['[']);
        const position = new vscode.Position(0, 1);

        const items = await provideCompletionItems(doc, position);

        const method = items.find((i: any) => i.label === 'method');
        expect((method.insertText as any).value).toContain('GET,POST,PUT,DELETE');
    });

    test('auth item triggers suggest command after insertion', async () => {
        const doc = makeDocument(['[']);
        const position = new vscode.Position(0, 1);

        const items = await provideCompletionItems(doc, position);

        const auth = items.find((i: any) => i.label === 'auth');
        expect(auth.command?.command).toBe('editor.action.triggerSuggest');
    });
});

describe('ui.color attribute completion', () => {
    test('suggests only the env attributes when the attribute precedes an env', async () => {
        const lines = ['[', 'env production {', '    host: "x",', '}'];
        const doc = makeDocument(lines);
        const position = new vscode.Position(0, 1);

        const items = await provideCompletionItems(doc, position);

        expect(items.map((i: any) => i.label)).toEqual(['ui.color', 'confirm']);
    });

    test('ui.color item uses a snippet with the palette choices', async () => {
        const lines = ['[', 'env production {', '}'];
        const doc = makeDocument(lines);
        const position = new vscode.Position(0, 1);

        const items = await provideCompletionItems(doc, position);

        expect((items[0].insertText as any).value).toBe('ui.color(${1|red,orange,yellow,green,blue,purple|})');
    });

    test('suggests ui.color after the ui namespace is typed', async () => {
        const lines = ['[ui.', 'env production {', '}'];
        const doc = makeDocument(lines);
        const position = new vscode.Position(0, 4);

        const items = await provideCompletionItems(doc, position);

        const item = items.find((i: any) => i.label === 'ui.color');
        expect(item.range).toEqual(new vscode.Range(0, 1, 0, 4));
    });

    test('suggests only the env attributes when a block comment separates the attribute from the env', async () => {
        const lines = ['[', '/* production', '   handle with care */', 'env production {', '}'];
        const doc = makeDocument(lines);
        const position = new vscode.Position(0, 1);

        const items = await provideCompletionItems(doc, position);

        expect(items.map((i: any) => i.label)).toEqual(['ui.color', 'confirm']);
    });

    test('does not suggest ui.color when the attribute precedes a request', async () => {
        const lines = ['[', 'rq get("http://localhost");'];
        const doc = makeDocument(lines);
        const position = new vscode.Position(0, 1);

        const items = await provideCompletionItems(doc, position);

        expect(items.find((i: any) => i.label === 'ui.color')).toBeUndefined();
    });

    test('does not suggest ui.color when no statement follows', async () => {
        const doc = makeDocument(['[']);
        const position = new vscode.Position(0, 1);

        const items = await provideCompletionItems(doc, position);

        expect(items.find((i: any) => i.label === 'ui.color')).toBeUndefined();
    });

    test('suggests the palette inside ui.color', async () => {
        const lines = ['[ui.color()]', 'env production {', '}'];
        const doc = makeDocument(lines);
        const position = new vscode.Position(0, 10);

        const items = await provideCompletionItems(doc, position);

        expect(items.map((i: any) => i.label)).toEqual(['red', 'orange', 'yellow', 'green', 'blue', 'purple']);
    });
});

describe('doc.description and confirm attribute completion', () => {
    test('suggests doc.description and confirm before a request', async () => {
        const doc = makeDocument(['[', 'rq get("http://localhost");']);
        const items = await provideCompletionItems(doc, new vscode.Position(0, 1));
        expect(['doc.description', 'confirm'].every(label => items.some((i: any) => i.label === label))).toBe(true);
    });

    test('doc.description item inserts a string literal snippet', async () => {
        const doc = makeDocument(['[', 'rq get("http://localhost");']);
        const items = await provideCompletionItems(doc, new vscode.Position(0, 1));
        expect(items.find((i: any) => i.label === 'doc.description').insertText.value).toBe('doc.description("$1")');
    });

    test('suggests doc.description after the doc namespace is typed', async () => {
        const doc = makeDocument(['[doc.', 'rq get("http://localhost");']);
        const items = await provideCompletionItems(doc, new vscode.Position(0, 5));
        expect(items.find((i: any) => i.label === 'doc.description').range).toEqual(new vscode.Range(0, 1, 0, 5));
    });
});

describe('output attribute completion', () => {
    test('output item inserts a string literal snippet before a request', async () => {
        const doc = makeDocument(['[', 'rq get("http://localhost");']);
        const items = await provideCompletionItems(doc, new vscode.Position(0, 1));
        expect(items.find((i: any) => i.label === 'output').insertText.value).toBe('output("$1")');
    });

    test('does not suggest output before an environment', async () => {
        const doc = makeDocument(['[', 'env local {', '}']);
        const items = await provideCompletionItems(doc, new vscode.Position(0, 1));
        expect(items.some((i: any) => i.label === 'output')).toBe(false);
    });
});

describe('ui.view attribute completion', () => {
    test('ui.view item inserts a string literal snippet before a request', async () => {
        const doc = makeDocument(['[', 'rq get("http://localhost");']);
        const items = await provideCompletionItems(doc, new vscode.Position(0, 1));
        expect(items.find((i: any) => i.label === 'ui.view').insertText.value).toBe('ui.view("$1")');
    });

    test('suggests ui.view after the ui namespace is typed', async () => {
        const doc = makeDocument(['[ui.', 'rq get("http://localhost");']);
        const items = await provideCompletionItems(doc, new vscode.Position(0, 4));
        expect(items.find((i: any) => i.label === 'ui.view').range).toEqual(new vscode.Range(0, 1, 0, 4));
    });

    test('does not suggest ui.view before an endpoint', async () => {
        const doc = makeDocument(['[', 'ep users("http://localhost") {', '}']);
        const items = await provideCompletionItems(doc, new vscode.Position(0, 1));
        expect(items.some((i: any) => i.label === 'ui.view')).toBe(false);
    });

    test('does not suggest ui.view before an environment', async () => {
        const doc = makeDocument(['[', 'env local {', '}']);
        const items = await provideCompletionItems(doc, new vscode.Position(0, 1));
        expect(items.some((i: any) => i.label === 'ui.view')).toBe(false);
    });
});
