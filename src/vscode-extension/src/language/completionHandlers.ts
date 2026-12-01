import * as vscode from 'vscode';
import * as path from 'path';
import * as rqClient from '../rqClient';
import { CompletionContext, listVariablesWithFallback } from './completionContext';
import {
    builtinFunctionItems,
    dollarPrefixItems,
    propertyItems,
    insideEnvOrAuthBlock,
    insideEpBody,
    insideArrayLiteral,
    insideHeadersLiteral,
    insideJsonLiteral,
    getActiveAuthBlock,
    getAuthAttributeContext,
    insideMethodAttributeValue,
    insideUiColorAttributeValue,
    insideDescriptionAttribute,
    insideUnclosedAttribute,
    attributeTarget,
    AuthAttributeContext,
    claimedParams,
    filterRequiredVars,
    sampleDataSnippet,
    COMMON_HEADERS,
    afterCommaTrigger,
    followsArgumentSeparator,
    HTTP_METHODS,
} from './completionHelpers';
import {
    REQUEST_PROPERTIES,
    ENDPOINT_PROPERTIES,
    parseVariables,
    declarationPattern,
    UI_COLORS,
} from './definitions';

export interface CompletionHandler {
    incomplete?: boolean;
    canHandle(ctx: CompletionContext): boolean;
    provide(ctx: CompletionContext): Promise<vscode.CompletionItem[] | undefined>;
}

export const epTemplateHandler: CompletionHandler = {
    canHandle: ({ linePrefix }) => /^\s*ep\s+[a-zA-Z_][a-zA-Z0-9_-]*\s*<[a-zA-Z0-9_-]*$/.test(linePrefix),
    async provide(ctx) {
        const { linePrefix, position, document } = ctx;
        const partial = linePrefix.match(/<([a-zA-Z0-9_-]*)$/)?.[1] ?? '';
        let replaceRange: vscode.Range | undefined;
        if (partial.length > 0) {
            const afterCursor = document.lineAt(position.line).text.substring(position.character);
            const trailingWord = afterCursor.match(/^([a-zA-Z0-9_-]*)/)?.[1] ?? '';
            replaceRange = new vscode.Range(position.line, position.character - partial.length, position.line, position.character + trailingWord.length);
        }
        try {
            const endpoints = await rqClient.listEndpoints(ctx.filePath, ctx.rootPath, ctx.drafts);
            return endpoints.filter(ep => ep.is_template).map(ep => {
                const item = new vscode.CompletionItem(ep.name, vscode.CompletionItemKind.Reference);
                item.detail = 'Endpoint template';
                item.insertText = ep.name;
                if (replaceRange) { item.range = replaceRange; }
                return item;
            });
        } catch {
            return undefined;
        }
    },
};

export const importHandler: CompletionHandler = {
    canHandle: ({ linePrefix }) =>
        /^\s*import$/.test(linePrefix) || /^\s*import\s+$/.test(linePrefix),
    async provide(ctx) {
        const { linePrefix, documentPrefix, document } = ctx;
        const hasNonImportContentBefore = /^\s*(let|protected|rq|ep|env|auth)\b/m.test(documentPrefix);
        const inRqOrEp = /\b(rq|ep)\s+\w+\s*\(/.test(documentPrefix);
        if (inRqOrEp || hasNonImportContentBefore) { return undefined; }

        const hasTrailingSpace = /^\s*import\s+$/.test(linePrefix);
        const currentDir = path.dirname(document.uri.fsPath);
        const allFiles = await vscode.workspace.findFiles('**/*.rq');
        const otherFiles = allFiles.filter(u => u.fsPath !== document.uri.fsPath);

        return otherFiles.map(fileUri => {
            const relativePath = path.relative(currentDir, fileUri.fsPath).replace(/\.rq$/, '').replace(/\\/g, '/');
            const item = new vscode.CompletionItem(relativePath, vscode.CompletionItemKind.File);
            item.detail = 'Import .rq file';
            item.insertText = hasTrailingSpace ? `"${relativePath}";` : ` "${relativePath}";`;
            item.commitCharacters = [';'];
            return item;
        });
    },
};

export const dollarPrefixHandler: CompletionHandler = {
    canHandle: ({ linePrefix }) => linePrefix.endsWith('$'),
    async provide({ documentPrefix }) {
        const inline = new RegExp(`(?:${declarationPattern('rq')}|${declarationPattern('ep')})\\([^;]*$`, 's').test(documentPrefix);
        return dollarPrefixItems(inline);
    },
};

export const letAssignmentHandler: CompletionHandler = {
    canHandle: ({ linePrefix }) =>
        /^\s*(?:protected\s+)?let\s+[a-zA-Z_][a-zA-Z0-9_-]*\s*=\s+[a-zA-Z0-9_-]*$/.test(linePrefix),
    async provide(ctx) {
        const { linePrefix, position, document } = ctx;
        const partial = linePrefix.match(/=\s*([a-zA-Z0-9_-]*)$/)?.[1] ?? '';
        let replaceRange: vscode.Range | undefined;
        if (partial.length > 0) {
            const afterCursor = document.lineAt(position.line).text.substring(position.character);
            const trailingWord = afterCursor.match(/^([a-zA-Z0-9_-]*)/)?.[1] ?? '';
            replaceRange = new vscode.Range(position.line, position.character - partial.length, position.line, position.character + trailingWord.length);
        }

        const jsonItem = new vscode.CompletionItem('${', vscode.CompletionItemKind.Snippet);
        jsonItem.detail = 'JSON object literal';
        jsonItem.sortText = '0${';
        jsonItem.insertText = new vscode.SnippetString('\\${\n\t${1:}\n}');
        if (replaceRange) { jsonItem.range = replaceRange; }

        const headersItem = new vscode.CompletionItem('$[', vscode.CompletionItemKind.Snippet);
        headersItem.detail = 'Headers dictionary';
        headersItem.sortText = '0$[';
        headersItem.insertText = new vscode.SnippetString('\\$["${1:Header-Name}": "${2:value}"]');
        if (replaceRange) { headersItem.range = replaceRange; }

        const builtins = builtinFunctionItems();
        if (replaceRange) { builtins.forEach(i => { i.range = replaceRange; }); }

        const suggestions: vscode.CompletionItem[] = [jsonItem, headersItem, ...builtins];
        const definedVarName = linePrefix.match(/^\s*(?:protected\s+)?let\s+([a-zA-Z_][a-zA-Z0-9_-]*)\s*=/)?.[1] ?? '';
        const varItems = await listVariablesWithFallback(ctx);
        varItems.forEach(v => {
            const label = typeof v.label === 'string' ? v.label : v.label.label;
            if (label === definedVarName) { return; }
            v.insertText = `${label};`;
            if (replaceRange) { v.range = replaceRange; }
            suggestions.push(v);
        });
        return suggestions;
    },
};

export const interpolationHandler: CompletionHandler = {
    canHandle: ({ linePrefix, documentPrefix }) =>
        /\{\{\s*([a-zA-Z0-9_-]*)$/.test(linePrefix) && !insideDescriptionAttribute(documentPrefix),
    async provide(ctx) {
        const { linePrefix, document, position, documentPrefix } = ctx;
        const interpolationMatch = linePrefix.match(/\{\{\s*([a-zA-Z0-9_-]*)$/);
        if (!interpolationMatch) { return undefined; }
        const partial = interpolationMatch[1];
        let replaceRange: vscode.Range | undefined;
        if (partial.length > 0) {
            const afterCursor = document.lineAt(position.line).text.substring(position.character);
            const trailingName = afterCursor.match(/^([a-zA-Z0-9_-]*)/)?.[1] ?? '';
            replaceRange = new vscode.Range(
                position.line, position.character - partial.length,
                position.line, position.character + trailingName.length
            );
        }
        const builtins = builtinFunctionItems();
        if (replaceRange) { builtins.forEach(i => { i.range = replaceRange; }); }
        try {
            const raw = await rqClient.listVariables(ctx.filePath, ctx.getEnvironment(), ctx.rootPath, ctx.drafts);
            const variables = filterRequiredVars(raw, documentPrefix, ctx.filePath);
            if (variables.length > 0) {
                const varItems = variables.map(v => {
                    const item = new vscode.CompletionItem(v.name, vscode.CompletionItemKind.Variable);
                    item.detail = v.value ? `= ${v.value}` : v.source;
                    item.insertText = v.name;
                    if (replaceRange) { item.range = replaceRange; }
                    return item;
                });
                return [...builtins, ...varItems];
            }
        } catch { /* fall through */ }
        const localVars = parseVariables(document);
        const varItems = localVars.map(v => {
            const item = new vscode.CompletionItem(v.name, vscode.CompletionItemKind.Variable);
            item.detail = `Variable (line ${v.line + 1})`;
            item.documentation = new vscode.MarkdownString(`Value: \`${v.value}\``);
            item.insertText = v.name;
            if (replaceRange) { item.range = replaceRange; }
            return item;
        });
        return [...builtins, ...varItems];
    },
};

export const codeChallengeMethodHandler: CompletionHandler = {
    canHandle: ({ linePrefix }) => /code_challenge_method\s*:\s*"?[^"]*$/.test(linePrefix),
    async provide({ linePrefix }) {
        const hasOpenQuote = /code_challenge_method\s*:\s*"/.test(linePrefix);
        return ['S256', 'plain'].map(val => {
            const item = new vscode.CompletionItem(val, vscode.CompletionItemKind.EnumMember);
            item.insertText = hasOpenQuote ? `${val}"` : `"${val}"`;
            return item;
        });
    },
};

export const propertyValueHandler: CompletionHandler = {
    canHandle: ({ linePrefix, documentPrefix }) => {
        if (!/^\s*"?[a-zA-Z_][a-zA-Z0-9_-]*"?\s*:\s*"?[a-zA-Z0-9_-]*$/.test(linePrefix)) { return false; }
        return insideEnvOrAuthBlock(documentPrefix) || insideHeadersLiteral(documentPrefix);
    },
    async provide(ctx) {
        const { linePrefix, position, document } = ctx;
        const partial = linePrefix.match(/:\s*"?([a-zA-Z0-9_-]*)$/)?.[1] ?? '';
        let replaceRange: vscode.Range | undefined;
        if (partial.length > 0) {
            const afterCursor = document.lineAt(position.line).text.substring(position.character);
            const trailingWord = afterCursor.match(/^([a-zA-Z0-9_-]*)/)?.[1] ?? '';
            replaceRange = new vscode.Range(position.line, position.character - partial.length, position.line, position.character + trailingWord.length);
        }
        const suggestions: vscode.CompletionItem[] = [...builtinFunctionItems()];
        const varItems = await listVariablesWithFallback(ctx);
        suggestions.push(...varItems);
        if (replaceRange) { suggestions.forEach(item => { item.range = replaceRange; }); }
        return suggestions;
    },
};

export const authPropertyNameHandler: CompletionHandler = {
    canHandle: ({ linePrefix, documentPrefix }) => {
        if (!/^\s*\w*$/.test(linePrefix)) { return false; }
        return getActiveAuthBlock(documentPrefix) !== null;
    },
    async provide({ documentPrefix }) {
        const authBlock = getActiveAuthBlock(documentPrefix);
        if (!authBlock) { return undefined; }
        const props = (await rqClient.authFields())[authBlock.authType];
        if (!props) { return undefined; }
        return props
            .filter(p => !authBlock.definedProps.has(p.name))
            .map(p => {
                const item = new vscode.CompletionItem(p.name, vscode.CompletionItemKind.Property);
                item.detail = p.required ? 'required' : 'optional';
                item.insertText = p.name === 'code_challenge_method'
                    ? new vscode.SnippetString('code_challenge_method: "${1|S256,plain|}"')
                    : new vscode.SnippetString(`${p.name}: "\${1:}"`);
                item.sortText = p.required ? `0${p.name}` : `1${p.name}`;
                return item;
            });
    },
};

export const authTypeHandler: CompletionHandler = {
    canHandle: ({ linePrefix }) =>
        linePrefix.endsWith('auth_type.') || /auth_type\.\w*$/.test(linePrefix),
    async provide(_ctx) {
        return [
            { name: 'bearer', detail: 'Bearer Token Authentication', description: 'Simple bearer token authentication. Requires: token' },
            { name: 'oauth2_authorization_code', detail: 'OAuth2 Authorization Code with PKCE', description: 'OAuth2 authorization code flow with PKCE' },
            { name: 'oauth2_client_credentials', detail: 'OAuth2 Client Credentials', description: 'OAuth2 client credentials flow' },
            { name: 'oauth2_implicit', detail: 'OAuth2 Implicit Flow', description: 'OAuth2 implicit flow' },
        ].map(t => {
            const item = new vscode.CompletionItem(t.name, vscode.CompletionItemKind.EnumMember);
            item.detail = t.detail;
            item.documentation = new vscode.MarkdownString(t.description);
            item.insertText = t.name;
            return item;
        });
    },
};

export const authDeclarationHandler: CompletionHandler = {
    canHandle: ({ documentPrefix }) => {
        const m = documentPrefix.match(/\bauth\s+\w+\s*\(([^{;]*)$/s);
        return !!m && !/auth_type\./.test(m[1]);
    },
    async provide(_ctx) {
        const item = new vscode.CompletionItem('auth_type', vscode.CompletionItemKind.EnumMember);
        item.detail = 'Auth type parameter';
        item.insertText = new vscode.SnippetString('auth_type.');
        item.command = { command: 'editor.action.triggerSuggest', title: 'Re-trigger completions' };
        return [item];
    },
};

function buildRqEpHandler(
    blockPattern: RegExp,
    props: typeof REQUEST_PROPERTIES,
    propNames: string[],
    isRq: boolean
): CompletionHandler {
    return {
        canHandle({ documentPrefix, linePrefix, triggerKind }) {
            if (!blockPattern.test(documentPrefix)) { return false; }
            if (insideHeadersLiteral(documentPrefix)) { return false; }
            if (insideJsonLiteral(documentPrefix)) { return false; }
            const atStartOfParams = new RegExp(`${declarationPattern(isRq ? 'rq' : 'ep')}\\(\\s*$`).test(linePrefix);
            const afterComma = afterCommaTrigger(linePrefix, triggerKind);
            const onNewLine = /^\s*\w*$/.test(linePrefix)
                && followsArgumentSeparator(documentPrefix, linePrefix);
            const atNamedValue = new RegExp(`\\b(${propNames.join('|')})\\s*:\\s*[a-zA-Z0-9_-]*$`).test(linePrefix);
            const partialInArgs = /[,(]\s*[a-zA-Z0-9_-]+$/.test(linePrefix);
            return atStartOfParams || afterComma || onNewLine || atNamedValue || partialInArgs;
        },
        async provide(ctx) {
            const { documentPrefix, linePrefix, position, document } = ctx;
            const matchResult = documentPrefix.match(blockPattern);
            if (!matchResult) { return undefined; }
            const matchedText = matchResult[0];

            const atNamedValue = new RegExp(`\\b(${propNames.join('|')})\\s*:\\s*[a-zA-Z0-9_-]*$`).test(linePrefix);
            if (atNamedValue) {
                const partial = linePrefix.match(/[a-zA-Z0-9_-]+$/)?.[0] ?? '';
                let replaceRange: vscode.Range | undefined;
                if (partial.length > 0) {
                    const afterCursor = document.lineAt(position.line).text.substring(position.character);
                    const trailingWord = afterCursor.match(/^([a-zA-Z0-9_-]*)/)?.[1] ?? '';
                    replaceRange = new vscode.Range(position.line, position.character - partial.length, position.line, position.character + trailingWord.length);
                }
                const suggestions: vscode.CompletionItem[] = [...builtinFunctionItems()];
                const varItems = await listVariablesWithFallback(ctx);
                suggestions.push(...varItems);
                if (replaceRange) { suggestions.forEach(item => { item.range = replaceRange; }); }
                return suggestions;
            }

            const argPartialMatch = linePrefix.match(/[,(]\s*([a-zA-Z0-9_-]+)$/) ?? linePrefix.match(/^\s*([a-zA-Z0-9_-]+)$/);
            const argPartial = argPartialMatch?.[1] ?? '';
            let replaceRange: vscode.Range | undefined;
            if (argPartial.length > 0) {
                const afterCursor = document.lineAt(position.line).text.substring(position.character);
                const trailingWord = afterCursor.match(/^([a-zA-Z0-9_-]*)/)?.[1] ?? '';
                replaceRange = new vscode.Range(position.line, position.character - argPartial.length, position.line, position.character + trailingWord.length);
            }

            const claimed = claimedParams(matchedText, propNames);
            const hasClaimedParams = props.some(p => claimed.has(p.name));
            const remainingProps = propertyItems(props, claimed, !hasClaimedParams);
            if (remainingProps.length === 0 && /^\s*$/.test(linePrefix)) { return undefined; }
            const suggestions: vscode.CompletionItem[] = [
                ...builtinFunctionItems(),
                ...remainingProps,
            ];
            try {
                const variables = filterRequiredVars(
                    await rqClient.listVariables(ctx.filePath, ctx.getEnvironment(), ctx.rootPath, ctx.drafts),
                    documentPrefix,
                    ctx.filePath
                );
                variables.forEach(v => {
                    const item = new vscode.CompletionItem(v.name, vscode.CompletionItemKind.Variable);
                    item.detail = v.value ? `= ${v.value}` : v.source;
                    item.insertText = v.name;
                    suggestions.push(item);
                });
            } catch { /* ignore */ }
            if (replaceRange) { suggestions.forEach(item => { item.range = replaceRange; }); }
            return suggestions;
        },
    };
}

export const rqBlockHandler = buildRqEpHandler(
    new RegExp(`${declarationPattern('rq')}\\([^;]*$`, 's'),
    REQUEST_PROPERTIES,
    ['url', 'headers', 'body', 'method'],
    true
);

export const epBlockHandler = buildRqEpHandler(
    new RegExp(`${declarationPattern('ep')}\\([^{;]*$`, 's'),
    ENDPOINT_PROPERTIES,
    ['url', 'headers', 'qs'],
    false
);

function authNameReplaceRange(ctx: CompletionContext, authContext: AuthAttributeContext): vscode.Range {
    const { linePrefix, document, position } = ctx;
    const typedOnLine = linePrefix.match(/[a-zA-Z0-9_-]*$/)?.[0] ?? '';
    const afterCursor = document.lineAt(position.line).text.substring(position.character);
    const trailingPattern = authContext.quoted ? /^[^"']*/ : /^[a-zA-Z0-9_-]*/;
    const trailingName = afterCursor.match(trailingPattern)?.[0] ?? '';
    return new vscode.Range(
        position.line, position.character - typedOnLine.length,
        position.line, position.character + trailingName.length
    );
}

export const authNameValueHandler: CompletionHandler = {
    incomplete: true,
    canHandle: ({ documentPrefix }) => getAuthAttributeContext(documentPrefix) !== null,
    async provide(ctx) {
        const authContext = getAuthAttributeContext(ctx.documentPrefix);
        if (!authContext) { return undefined; }
        try {
            const authConfigs = await rqClient.listAuthConfigs(ctx.filePath, ctx.rootPath, ctx.drafts);
            const range = authNameReplaceRange(ctx, authContext);
            return authConfigs.map(a => {
                const item = new vscode.CompletionItem(a.name, vscode.CompletionItemKind.Reference);
                item.detail = a.auth_type;
                item.insertText = authContext.quoted ? a.name : `"${a.name}"`;
                item.range = range;
                return item;
            });
        } catch { return undefined; }
    },
};

export const methodValueHandler: CompletionHandler = {
    canHandle: ({ documentPrefix }) => insideMethodAttributeValue(documentPrefix),
    async provide() {
        return HTTP_METHODS.map((method, index) => {
            const item = new vscode.CompletionItem(method, vscode.CompletionItemKind.EnumMember);
            item.detail = 'HTTP method';
            item.sortText = String(index);
            return item;
        });
    },
};

export const uiColorValueHandler: CompletionHandler = {
    canHandle: ({ documentPrefix }) => insideUiColorAttributeValue(documentPrefix),
    async provide() {
        return UI_COLORS.map((color, index) => {
            const item = new vscode.CompletionItem(color, vscode.CompletionItemKind.EnumMember);
            item.detail = 'Environment color';
            item.sortText = String(index);
            return item;
        });
    },
};

function textAfterLine(ctx: CompletionContext): string {
    const { document, position } = ctx;
    const lastLine = Math.min(document.lineCount - 1, position.line + 50);
    if (lastLine <= position.line) { return ''; }
    return document.getText(new vscode.Range(
        new vscode.Position(position.line + 1, 0),
        new vscode.Position(lastLine, document.lineAt(lastLine).text.length)
    ));
}

function uiColorAttributeItem(ctx: CompletionContext, bracketOffset: number): vscode.CompletionItem {
    const item = new vscode.CompletionItem('ui.color', vscode.CompletionItemKind.Keyword);
    item.detail = 'Environment color';
    item.documentation = new vscode.MarkdownString('Marks the next `env` with a color shown in the Requests view.\n\n**Example:** `[ui.color(red)]`');
    item.insertText = new vscode.SnippetString(`ui.color(\${1|${UI_COLORS.join(',')}|})`);
    item.filterText = 'ui.color';
    item.range = new vscode.Range(ctx.position.line, bracketOffset + 1, ctx.position.line, ctx.position.character);
    return item;
}

function uiViewAttributeItem(ctx: CompletionContext, bracketOffset: number): vscode.CompletionItem {
    const item = new vscode.CompletionItem('ui.view', vscode.CompletionItemKind.Keyword);
    item.detail = 'Present the JSON response with an HTML template';
    item.documentation = new vscode.MarkdownString('Renders the JSON response of the next `rq` with a [LiquidJS](https://liquidjs.com/tutorials/intro-to-liquid.html) HTML template, shown in the **View** tab of the results.\n\n**Example:** `[ui.view("views/orders.html")]`');
    item.insertText = new vscode.SnippetString('ui.view("$1")');
    item.filterText = 'ui.view';
    item.range = new vscode.Range(ctx.position.line, bracketOffset + 1, ctx.position.line, ctx.position.character);
    return item;
}

function confirmAttributeItem(): vscode.CompletionItem {
    const item = new vscode.CompletionItem('confirm', vscode.CompletionItemKind.Keyword);
    item.detail = 'Ask before sending';
    item.documentation = new vscode.MarkdownString('Asks for confirmation before the request is sent. Applies to an `rq`, every request of an `ep`, or every request run against an `env`.\n\n**Example:** `[confirm]`');
    item.insertText = 'confirm';
    return item;
}

export const attributeHandler: CompletionHandler = {
    canHandle: ({ linePrefix }) => /^\s*\[([\w.]*)$/.test(linePrefix),
    async provide(ctx) {
        const { linePrefix, documentPrefix, position } = ctx;
        const bracketOffset = linePrefix.lastIndexOf('[');
        const blockTextBeforeBracket = ctx.document.getText(new vscode.Range(
            new vscode.Position(Math.max(0, position.line - 50), 0),
            new vscode.Position(position.line, bracketOffset)
        ));
        if (insideArrayLiteral(blockTextBeforeBracket) || insideEnvOrAuthBlock(documentPrefix)) {
            return undefined;
        }
        if (attributeTarget(textAfterLine(ctx)) === 'env') {
            return [uiColorAttributeItem(ctx, bracketOffset), confirmAttributeItem()];
        }

        const methodItem = new vscode.CompletionItem('method', vscode.CompletionItemKind.Keyword);
        methodItem.detail = 'Override request method';
        methodItem.documentation = new vscode.MarkdownString('Sets the HTTP method for the next `rq` statement.\n\n**Example:** `[method(POST)]`');
        methodItem.insertText = new vscode.SnippetString(`method(\${1|${HTTP_METHODS.join(',')}|})`);

        const timeoutItem = new vscode.CompletionItem('timeout', vscode.CompletionItemKind.Keyword);
        timeoutItem.detail = 'Request timeout in seconds';
        timeoutItem.documentation = new vscode.MarkdownString('Sets the timeout (in seconds) for the next `rq` statement.\n\n**Example:** `[timeout(30)]`');
        timeoutItem.insertText = new vscode.SnippetString('timeout(${1:30})');

        const authItem = new vscode.CompletionItem('auth', vscode.CompletionItemKind.Keyword);
        authItem.detail = 'Auth provider name';
        authItem.documentation = new vscode.MarkdownString('Attaches an auth provider to the next `rq` statement.\n\n**Example:** `[auth("my_bearer")]`');
        authItem.insertText = new vscode.SnippetString('auth("$1")');
        authItem.command = { command: 'editor.action.triggerSuggest', title: 'Re-trigger completions' };

        const requiredItem = new vscode.CompletionItem('required', vscode.CompletionItemKind.Keyword);
        requiredItem.detail = 'Require variable at runtime';
        requiredItem.documentation = new vscode.MarkdownString('Marks a variable as required.\n\n**Example:** `[required(user_id)]`');
        requiredItem.insertText = new vscode.SnippetString('required(${1:var_name})');

        const descriptionItem = new vscode.CompletionItem('doc.description', vscode.CompletionItemKind.Keyword);
        descriptionItem.detail = 'Describe what the request does';
        descriptionItem.documentation = new vscode.MarkdownString('Describes the next `rq` or `ep` in plain words. The text is not interpolated.\n\n**Example:** `[doc.description("List every user")]`');
        descriptionItem.insertText = new vscode.SnippetString('doc.description("$1")');
        descriptionItem.filterText = 'doc.description';
        descriptionItem.range = new vscode.Range(position.line, bracketOffset + 1, position.line, position.character);

        const outputItem = new vscode.CompletionItem('output', vscode.CompletionItemKind.Keyword);
        outputItem.detail = 'Write the response body to a file';
        outputItem.documentation = new vscode.MarkdownString('Writes the body of the next `rq` to a file, or sets the folder for the binary bodies of an `ep`. A path ending with `/` is a folder.\n\n**Example:** `[output("downloads/report.pdf")]`');
        outputItem.insertText = new vscode.SnippetString('output("$1")');

        const items = [methodItem, timeoutItem, authItem, requiredItem, descriptionItem, confirmAttributeItem(), outputItem];
        return attributeTarget(textAfterLine(ctx)) === 'ep' ? items : [...items, uiViewAttributeItem(ctx, bracketOffset)];
    },
};

export const headerKeyHandler: CompletionHandler = {
    canHandle: ({ linePrefix, documentPrefix, triggerKind }) => {
        if (linePrefix.endsWith('$[')) { return true; }
        if (afterCommaTrigger(linePrefix, triggerKind)) { return insideHeadersLiteral(documentPrefix); }
        if (!/^\s*"?([a-zA-Z0-9_-]*)$/.test(linePrefix)) { return false; }
        return insideHeadersLiteral(documentPrefix) && followsArgumentSeparator(documentPrefix, linePrefix);
    },
    async provide(ctx) {
        const { linePrefix, document, position, triggerKind } = ctx;
        const isFreshOpen = linePrefix.endsWith('$[');
        const isAfterComma = !isFreshOpen && afterCommaTrigger(linePrefix, triggerKind);
        const headerKeyMatch = (isFreshOpen || isAfterComma) ? null : linePrefix.match(/^\s*"?([a-zA-Z0-9_-]*)$/);
        if (!isFreshOpen && !isAfterComma && !headerKeyMatch) { return undefined; }
        const partial = headerKeyMatch?.[1] ?? '';
        const hasOpenQuote = !isFreshOpen && !isAfterComma && /["'][a-zA-Z0-9_-]*$/.test(linePrefix);
        const afterLine = document.lineAt(position.line).text.substring(position.character);
        const trailingKey = afterLine.match(/^([a-zA-Z0-9_-]*)/)?.[1] ?? '';
        const trailingQuote = hasOpenQuote && afterLine.charAt(trailingKey.length) === '"' ? 1 : 0;
        const replaceRange = new vscode.Range(
            position.line, position.character - partial.length - (hasOpenQuote ? 1 : 0),
            position.line, position.character + trailingKey.length + trailingQuote
        );
        return COMMON_HEADERS.map(header => {
            const item = new vscode.CompletionItem(header, vscode.CompletionItemKind.Value);
            item.detail = 'HTTP header';
            item.insertText = new vscode.SnippetString(`"${header}": "\${1:}"`);
            item.range = replaceRange;
            return item;
        });
    },
};

export const functionArgHandler: CompletionHandler = {
    canHandle: ({ linePrefix }) => {
        const match = /\b(io\.read_file|io\.read_json|datetime\.now)\(([^)]*)$/.exec(linePrefix);
        if (!match) { return false; }
        const quoteCount = (match[2].match(/"/g) ?? []).length;
        return quoteCount % 2 === 0;
    },
    async provide(ctx) {
        const variables = await listVariablesWithFallback(ctx);
        const declaringVar = ctx.linePrefix.match(/^\s*(?:protected\s+)?let\s+([a-zA-Z_][a-zA-Z0-9_]*)\s*=/)?.[1];
        if (!declaringVar) { return variables; }
        return variables.filter(v => {
            const label = typeof v.label === 'string' ? v.label : v.label.label;
            return label !== declaringVar;
        });
    },
};

export const namespaceHandler: CompletionHandler = {
    canHandle: ({ linePrefix }) => /\b(io|random|datetime)\.[a-zA-Z_]*$/.test(linePrefix),
    async provide({ linePrefix, position, document }) {
        const match = linePrefix.match(/\b(io|random|datetime)\.([a-zA-Z_]*)$/);
        if (!match) { return undefined; }
        const ns = match[1];
        const partial = match[2];
        let replaceRange: vscode.Range | undefined;
        if (partial.length > 0) {
            const afterCursor = document.lineAt(position.line).text.substring(position.character);
            const trailingWord = afterCursor.match(/^([a-zA-Z_]*)/)?.[1] ?? '';
            replaceRange = new vscode.Range(position.line, position.character - partial.length, position.line, position.character + trailingWord.length);
        }
        const applyRange = (item: vscode.CompletionItem): vscode.CompletionItem => {
            if (replaceRange) { item.range = replaceRange; }
            return item;
        };
        if (ns === 'io') {
            return [
                applyRange((() => {
                    const i = new vscode.CompletionItem('read_file', vscode.CompletionItemKind.Function);
                    i.detail = 'io.read_file(path: string) → string';
                    i.documentation = new vscode.MarkdownString('Reads a file relative to the current .rq file and returns its contents as a string\n\n**Parameters:**\n- path: string - Relative or absolute path to the file to read');
                    i.insertText = new vscode.SnippetString('read_file($1)');
                    i.command = { command: 'editor.action.triggerParameterHints', title: 'Trigger parameter hints' };
                    return i;
                })()),
                applyRange((() => {
                    const i = new vscode.CompletionItem('read_json', vscode.CompletionItemKind.Function);
                    i.detail = 'io.read_json(path: string) → json';
                    i.documentation = new vscode.MarkdownString('Reads a JSON file relative to the current .rq file as a JSON value, so rq sends it with Content-Type: application/json\n\n**Parameters:**\n- path: string - Relative or absolute path to the JSON file to read');
                    i.insertText = new vscode.SnippetString('read_json($1)');
                    i.command = { command: 'editor.action.triggerParameterHints', title: 'Trigger parameter hints' };
                    return i;
                })()),
            ];
        }
        if (ns === 'random') {
            return [applyRange((() => {
                const i = new vscode.CompletionItem('guid', vscode.CompletionItemKind.Function);
                i.detail = 'random.guid() → string';
                i.documentation = new vscode.MarkdownString('Generates a random GUID (UUID v4)');
                i.insertText = new vscode.SnippetString('guid()');
                return i;
            })())];
        }
        if (ns === 'datetime') {
            return [applyRange((() => {
                const i = new vscode.CompletionItem('now', vscode.CompletionItemKind.Function);
                i.detail = 'datetime.now(format?: string) → string';
                i.documentation = new vscode.MarkdownString('Returns the current date and time.\n\n**Parameters:**\n- format: string (optional) - The format string (e.g. "yyyy-MM-dd HH:mm:ss"). Supports yyyy, MM, dd, HH, mm, ss aliases as well as strftime specifiers.');
                i.insertText = new vscode.SnippetString('now(${1:})');
                i.command = { command: 'editor.action.triggerParameterHints', title: 'Trigger parameter hints' };
                return i;
            })())];
        }
        return [];
    },
};

export const topLevelKeywordHandler: CompletionHandler = {
    canHandle: ({ linePrefix, documentPrefix, triggerKind }) => {
        if (!/^\s*\w*$/.test(linePrefix)) { return false; }
        if (insideUnclosedAttribute(documentPrefix)) { return false; }
        if (/^\s*$/.test(linePrefix) && triggerKind === vscode.CompletionTriggerKind.TriggerCharacter) { return false; }
        return true;
    },
    async provide(ctx) {
        const { documentPrefix } = ctx;
        const rqMatch = documentPrefix.match(/\brq\s+\w+\s*\([^;]*$/s);
        const epMatch = documentPrefix.match(/\bep\s+\w+\s*\([^{;]*$/s);
        if (rqMatch || epMatch || insideEnvOrAuthBlock(documentPrefix)) { return undefined; }

        const kw = (label: string, detail: string, sort: string) => {
            const i = new vscode.CompletionItem(label, vscode.CompletionItemKind.Keyword);
            i.detail = detail;
            i.insertText = label + ' ';
            i.sortText = sort;
            return i;
        };

        if (insideEpBody(documentPrefix)) {
            return [
                kw('rq', 'HTTP request keyword', 'rq_0kw'),
                (() => {
                    const i = new vscode.CompletionItem('rq …', vscode.CompletionItemKind.Module);
                    i.detail = 'HTTP request snippet';
                    i.insertText = new vscode.SnippetString('rq ${1:list}($0);');
                    i.sortText = 'rq_1sn';
                    return i;
                })(),
            ];
        }

        const hasNonImportContent = /^\s*(let|protected|rq|ep|env|auth)\b/m.test(documentPrefix);
        return [
            kw('auth', 'Auth block keyword', 'auth_0kw'),
            (() => {
                const i = new vscode.CompletionItem('auth bearer', vscode.CompletionItemKind.Module);
                i.detail = 'Auth block — Bearer Token';
                i.insertText = new vscode.SnippetString('auth ${1:my_auth}(auth_type.bearer) {\n\ttoken: ${2:api_token},\n}');
                i.sortText = 'auth_2bearer';
                return i;
            })(),
            (() => {
                const i = new vscode.CompletionItem('auth oauth2_authorization_code', vscode.CompletionItemKind.Module);
                i.detail = 'Auth block — OAuth2 Authorization Code with PKCE';
                Object.assign(i, sampleDataSnippet('auth ${1:my_auth}(auth_type.oauth2_authorization_code) {\n\tclient_id: ${2:client_id},\n\tauthorization_url: "${3:https://auth.example.com/oauth2/authorize}",\n\ttoken_url: "${4:https://auth.example.com/oauth2/token}",\n\tredirect_uri: "${5:http://localhost:8080/callback}",\n\tscope: "${6:openid profile}",\n}', [3, 4, 6]));
                i.sortText = 'auth_2oauth_ac';
                return i;
            })(),
            (() => {
                const i = new vscode.CompletionItem('auth oauth2_client_credentials (cert_file)', vscode.CompletionItemKind.Module);
                i.detail = 'Auth block — OAuth2 Client Credentials (certificate)';
                Object.assign(i, sampleDataSnippet('auth ${1:my_auth}(auth_type.oauth2_client_credentials) {\n\tclient_id: ${2:client_id},\n\tcert_file: "${3:./client-cert.p12}",\n\tcert_password: ${4:cert_password},\n\ttoken_url: "${5:https://auth.example.com/oauth2/token}",\n\tscope: "${6:api.read}",\n}', [3, 5, 6]));
                i.sortText = 'auth_2oauth_cc_cert';
                return i;
            })(),
            (() => {
                const i = new vscode.CompletionItem('auth oauth2_client_credentials (client_secret)', vscode.CompletionItemKind.Module);
                i.detail = 'Auth block — OAuth2 Client Credentials (client secret)';
                Object.assign(i, sampleDataSnippet('auth ${1:my_auth}(auth_type.oauth2_client_credentials) {\n\tclient_id: ${2:client_id},\n\tclient_secret: ${3:client_secret},\n\ttoken_url: "${4:https://auth.example.com/oauth2/token}",\n\tscope: "${5:api.read}",\n}', [4, 5]));
                i.sortText = 'auth_2oauth_cc_secret';
                return i;
            })(),
            (() => {
                const i = new vscode.CompletionItem('auth oauth2_implicit', vscode.CompletionItemKind.Module);
                i.detail = 'Auth block — OAuth2 Implicit Flow';
                Object.assign(i, sampleDataSnippet('auth ${1:my_auth}(auth_type.oauth2_implicit) {\n\tclient_id: ${2:client_id},\n\tauthorization_url: "${3:https://auth.example.com/oauth2/authorize}",\n\tredirect_uri: "${4:https://app.example.com/callback}",\n\tscope: "${5:openid profile}",\n}', [3, 4, 5]));
                i.sortText = 'auth_2oauth_impl';
                return i;
            })(),
            kw('ep', 'Endpoint block keyword', 'ep_0kw'),
            (() => {
                const i = new vscode.CompletionItem('ep …', vscode.CompletionItemKind.Module);
                i.detail = 'Endpoint block snippet';
                Object.assign(i, sampleDataSnippet('ep ${1:ep_name}("${2:http://localhost:8080/path}") {\n\t$0\n}', [2]));
                i.sortText = 'ep_1sn';
                return i;
            })(),
            (() => {
                const i = new vscode.CompletionItem('ep crud', vscode.CompletionItemKind.Module);
                i.detail = 'CRUD endpoint snippet';
                Object.assign(i, sampleDataSnippet(
                    'ep ${1:resources}("${2:http://localhost:8080/resources}") {\n\trq list();\n\n\t[required(${3:resource_id})]\n\trq get($3);\n\n\trq post(body: io.read_json("$1-post.json"));\n\n\t[required($3)]\n\trq put($3, body: io.read_json("$1-put.json"));\n\n\t[required($3)]\n\trq patch($3, body: io.read_json("$1-patch.json"));\n\n\t[required($3)]\n\trq delete($3);\n}$0',
                    [2]
                ));
                i.sortText = 'ep_2crud';
                return i;
            })(),
            kw('env', 'Environment block keyword', 'env_0kw'),
            (() => {
                const i = new vscode.CompletionItem('env …', vscode.CompletionItemKind.Module);
                i.detail = 'Environment block snippet';
                Object.assign(i, sampleDataSnippet('env ${1:local} {\n\t${2:base_url}: "${3:http://localhost:8080}",\n}', [3]));
                i.sortText = 'env_1sn';
                return i;
            })(),
            ...(!hasNonImportContent ? [kw('import', 'Import directive keyword', 'import_0kw')] : []),
            kw('let', 'Variable declaration keyword', 'let_0kw'),
            kw('protected', 'Protected variable declaration keyword', 'protected_0kw'),
            kw('rq', 'HTTP request keyword', 'rq_0kw'),
            (() => {
                const i = new vscode.CompletionItem('rq …', vscode.CompletionItemKind.Module);
                i.detail = 'HTTP request snippet';
                Object.assign(i, sampleDataSnippet('rq ${1:rq_name}("${2:http://localhost:8080/path}");$0', [2]));
                i.sortText = 'rq_1sn';
                return i;
            })(),
        ];
    },
};

export const ALL_HANDLERS: CompletionHandler[] = [
    authNameValueHandler,
    methodValueHandler,
    uiColorValueHandler,
    epTemplateHandler,
    importHandler,
    dollarPrefixHandler,
    letAssignmentHandler,
    interpolationHandler,
    codeChallengeMethodHandler,
    propertyValueHandler,
    authPropertyNameHandler,
    authTypeHandler,
    authDeclarationHandler,
    rqBlockHandler,
    epBlockHandler,
    attributeHandler,
    headerKeyHandler,
    functionArgHandler,
    namespaceHandler,
    topLevelKeywordHandler,
];
