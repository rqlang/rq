import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import * as vscode from 'vscode';
import { clearDownloads, confirmRequest, RequestRunner } from '../../src/commands/runRequest';
import { RequestExplorerProvider } from '../../src/requestExplorer';
import { createExplorerState } from '../memento-mock';
import * as cliService from '../../src/rqClient';
import * as auth from '../../src/auth';
import { OAuthProvider } from '../../src/auth/oauthProvider';
import * as webviewGenerator from '../../src/ui/webviewGenerator';

// Mock dependencies
jest.mock('../../src/requestExplorer', () => {
    const originalModule = jest.requireActual('../../src/requestExplorer');
    return {
        ...originalModule,
        RequestExplorerProvider: jest.fn().mockImplementation(() => ({
            getSelectedEnvironment: jest.fn(),
            setSelectedEnvironment: jest.fn(),
            refresh: jest.fn(),
            getTreeItem: jest.fn(),
            getChildren: jest.fn(),
            setItemLoading: jest.fn(),
            setItemRunning: jest.fn(),
            setTreeLoading: jest.fn()
        }))
    };
});
jest.mock('../../src/rqClient');
jest.mock('../../src/auth');
jest.mock('../../src/ui/webviewGenerator');

// Import RequestTreeItem after mocking
import { RequestTreeItem } from '../../src/requestExplorer';

const STORAGE_DIR = path.join(os.tmpdir(), 'rq-run-request-test-storage');

describe('runRequest Commands', () => {
    let context: vscode.ExtensionContext;
    let provider: RequestExplorerProvider;
    let outputChannel: vscode.OutputChannel;
    let requestRunner: RequestRunner;
    let mockWebviewPanel: any;

    beforeEach(() => {
        jest.clearAllMocks();

        // Mock context
        context = {
            subscriptions: [],
            globalStorageUri: { fsPath: STORAGE_DIR }
        } as unknown as vscode.ExtensionContext;

        // Mock provider
        provider = new RequestExplorerProvider('root', createExplorerState());
        provider.getSelectedEnvironment = jest.fn().mockReturnValue('dev');

        // Mock output channel
        outputChannel = {
            appendLine: jest.fn(),
            show: jest.fn()
        } as unknown as vscode.OutputChannel;

        // Mock Webview Panel
        mockWebviewPanel = {
            webview: {
                html: '',
                onDidReceiveMessage: jest.fn(),
                postMessage: jest.fn()
            },
            reveal: jest.fn(),
            onDidDispose: jest.fn(),
            title: ''
        };
        (vscode.window.createWebviewPanel as jest.Mock).mockImplementation(() => mockWebviewPanel);

        // Mock withProgress to execute callback immediately
        (vscode.window.withProgress as jest.Mock).mockImplementation(async (options, callback) => {
            return callback(
                { report: jest.fn() },
                { isCancellationRequested: false, onCancellationRequested: jest.fn().mockReturnValue({ dispose: jest.fn() }) }
            );
        });

        // Instantiate RequestRunner
        requestRunner = new RequestRunner(context, outputChannel);

        // Mock cliService defaults
        (cliService as any).showRequest.mockResolvedValue({
            name: 'test-req',
            method: 'GET',
            url: 'http://localhost',
            headers: {},
            file: 'test.rq',
            line: 1,
            character: 0,
            requiredVariables: []
        });
        (cliService as any).executeRequest.mockResolvedValue({
            results: [{
                request_name: 'test-req',
                status: 200,
                body: '{}',
                elapsed_ms: 100,
                method: 'GET',
                url: 'http://localhost',
                response_headers: { 'content-type': 'application/json' },
                request_headers: {}
            }],
            stderr: ''
        });

        // Mock auth
        (auth as any).performOAuth2Flow.mockResolvedValue('mock-token');

        // Mock webview
        (webviewGenerator as any).getWebviewContent.mockReturnValue('<html></html>');
        (webviewGenerator as any).getErrorWebviewContent.mockResolvedValue('<html>error</html>');
    });

    describe('rq.runRequest', () => {
        test('runs request successfully', async () => {
            const request = { name: 'test-req', endpoint: 'GET /', file: 'test.rq', request_file: 'test.rq', line: 0, character: 0 };
            const item = new RequestTreeItem('test-req', request, 0);

            (cliService.showRequest as jest.Mock).mockResolvedValue({ name: 'test-req', requiredVariables: [] });
            (cliService.executeRequest as jest.Mock).mockResolvedValue({
                results: [{ 
                    status: 200, 
                    body: '{}',
                    elapsed_ms: 100,
                    method: 'GET',
                    url: 'http://localhost',
                    response_headers: { 'content-type': 'application/json' },
                    request_headers: {}
                }],
                stderr: ''
            });
            (webviewGenerator.getWebviewContent as jest.Mock).mockResolvedValue('<html></html>');

            await requestRunner.runRequest(item, provider);

            expect(cliService.executeRequest).toHaveBeenCalledWith(expect.objectContaining({
                requestName: 'test-req',
                environment: 'dev'
            }));
            expect(vscode.window.createWebviewPanel).toHaveBeenCalled();
            expect(mockWebviewPanel.webview.html).toBe('<html></html>');
            expect(provider.setItemRunning).toHaveBeenCalledTimes(2);
            expect(provider.setItemRunning).toHaveBeenNthCalledWith(1, item, true);
            expect(provider.setItemRunning).toHaveBeenNthCalledWith(2, item, false);
        });

        test('acquires an OAuth2 token when rq-lib asks for one', async () => {
            const request = { name: 'auth-req', endpoint: 'GET /', file: 'test.rq', request_file: 'test.rq', line: 0, character: 0 };
            const item = new RequestTreeItem('auth-req', request, 0);
            const pendingAuth = {
                name: 'my-auth',
                auth_type: 'oauth2_authorization_code',
                fields: {},
                file: 'test.rq',
                line: 0,
                character: 0,
                token_required: true,
            };

            (cliService.showRequest as jest.Mock).mockResolvedValue({ name: 'auth-req', requiredVariables: [] });
            (auth.performOAuth2Flow as jest.Mock).mockResolvedValue('mock-token');
            let acquired: string | undefined;
            (cliService.executeRequest as jest.Mock).mockImplementation(async (options: cliService.ExecuteRequestOptions) => {
                acquired = await options.acquireToken?.(pendingAuth);
                return { results: [{}] };
            });

            await requestRunner.runRequest(item, provider);

            expect(auth.performOAuth2Flow).toHaveBeenCalledWith(pendingAuth, expect.any(OAuthProvider));
            expect(acquired).toBe('mock-token');
            expect(provider.setItemRunning).toHaveBeenCalledTimes(2);
            expect(provider.setItemRunning).toHaveBeenNthCalledWith(1, item, true);
            expect(provider.setItemRunning).toHaveBeenNthCalledWith(2, item, false);
        });

        test('runs the request against the file that declares it with its required variables', async () => {
            const request = { name: 'auth-req', endpoint: 'GET /', file: '/workspace/sub/test.rq', request_file: '/workspace/sub/test.rq', line: 0, character: 0 };
            const item = new RequestTreeItem('auth-req', request, 0);

            (cliService.showRequest as jest.Mock).mockResolvedValue({ name: 'auth-req', requiredVariables: ['user_id'] });
            (vscode.window.showInputBox as jest.Mock).mockResolvedValueOnce('42');
            (cliService.executeRequest as jest.Mock).mockResolvedValue({ results: [{}] });

            await requestRunner.runRequest(item, provider);

            expect(cliService.executeRequest).toHaveBeenCalledWith(expect.objectContaining({
                sourceFile: '/workspace/sub/test.rq',
                variables: { user_id: '42' }
            }));
        });

        test('handles execution error', async () => {
            const request = { name: 'error-req', endpoint: 'GET /', file: 'test.rq', request_file: 'test.rq', line: 0, character: 0 };
            const item = new RequestTreeItem('error-req', request, 0);

            (cliService.executeRequest as jest.Mock).mockRejectedValue(new Error('Execution failed'));

            await requestRunner.runRequest(item, provider);

            expect(vscode.window.showErrorMessage).not.toHaveBeenCalled();
            expect(vscode.window.createWebviewPanel).toHaveBeenCalled();
            expect(webviewGenerator.getErrorWebviewContent).toHaveBeenCalledWith(
                expect.anything(),
                'error-req',
                'Execution failed',
                expect.anything()
            );
            expect(mockWebviewPanel.webview.html).toBe('<html>error</html>');
            expect(provider.setItemRunning).toHaveBeenCalledTimes(2);
            expect(provider.setItemRunning).toHaveBeenNthCalledWith(1, item, true);
            expect(provider.setItemRunning).toHaveBeenNthCalledWith(2, item, false);
        });

        test('filters cargo output from error message', async () => {
            const request = { name: 'fail-req', endpoint: 'GET /', file: 'test.rq', request_file: 'test.rq', line: 0, character: 0 };
            const item = new RequestTreeItem('fail-req', request, 0);

            const stderr = [
                'Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.07s',
                'Running `target/debug/rq request run -n api/get`',
                'error: invalid value',
                'For more information, try \'--help\'.'
            ].join('\n');

            (cliService.executeRequest as jest.Mock).mockResolvedValue({
                results: [],
                stderr: stderr
            });

            await requestRunner.runRequest(item, provider);

            expect(vscode.window.showErrorMessage).not.toHaveBeenCalled();
            expect(vscode.window.createWebviewPanel).toHaveBeenCalled();
            expect(webviewGenerator.getErrorWebviewContent).toHaveBeenCalledWith(
                expect.anything(),
                'fail-req',
                'error: invalid value',
                expect.anything()
            );
            expect(mockWebviewPanel.webview.html).toBe('<html>error</html>');
            expect(provider.setItemRunning).toHaveBeenCalledTimes(2);
            expect(provider.setItemRunning).toHaveBeenNthCalledWith(1, item, true);
            expect(provider.setItemRunning).toHaveBeenNthCalledWith(2, item, false);
        });
    });

    describe('webview messages', () => {
        const runAndGetMessageHandler = async (response: Record<string, unknown> = { body: '{"key":"value"}' }): Promise<(message: any) => void> => {
            const request = { name: 'test-req', endpoint: 'GET /', file: 'test.rq', request_file: 'test.rq', line: 0, character: 0 };
            const item = new RequestTreeItem('test-req', request, 0);

            (cliService.executeRequest as jest.Mock).mockResolvedValue({
                results: [{
                    request_name: 'test-req',
                    status: 200,
                    elapsed_ms: 100,
                    method: 'GET',
                    url: 'http://localhost',
                    response_headers: {},
                    request_headers: {},
                    ...response
                }],
                stderr: ''
            });

            await requestRunner.runRequest(item, provider);

            return mockWebviewPanel.webview.onDidReceiveMessage.mock.calls[0][0];
        };

        test('copy command writes provided text to the clipboard', async () => {
            const handler = await runAndGetMessageHandler();

            handler({ command: 'copy', text: 'Content-Type: application/json' });

            expect(vscode.env.clipboard.writeText).toHaveBeenCalledWith('Content-Type: application/json');
            expect(vscode.window.showInformationMessage).toHaveBeenCalledWith('Copied to clipboard');
        });

        test('copy command ignores messages without string text', async () => {
            const handler = await runAndGetMessageHandler();

            handler({ command: 'copy' });

            expect(vscode.env.clipboard.writeText).not.toHaveBeenCalled();
        });

        test('copyBody command writes the last response body to the clipboard', async () => {
            const handler = await runAndGetMessageHandler();

            handler({ command: 'copyBody' });

            expect(vscode.env.clipboard.writeText).toHaveBeenCalledWith('{"key":"value"}');
            expect(vscode.window.showInformationMessage).toHaveBeenCalledWith('Body copied to clipboard');
        });

        const binaryResponse = { body: '', body_file: { media_type: 'image/png', file_name: 'logo.png', size: 3, binary: true, path: '/downloads/id/logo.png' } };

        test('openBody opens the saved binary body', async () => {
            const handler = await runAndGetMessageHandler(binaryResponse);

            handler({ command: 'openBody' });

            expect(vscode.commands.executeCommand).toHaveBeenCalledWith('vscode.open', { fsPath: '/downloads/id/logo.png' });
        });

        test('revealBody reveals the saved binary body in the file explorer', async () => {
            const handler = await runAndGetMessageHandler(binaryResponse);

            handler({ command: 'revealBody' });

            expect(vscode.commands.executeCommand).toHaveBeenCalledWith('revealFileInOS', { fsPath: '/downloads/id/logo.png' });
        });

        test('copyBody copies the path of a saved binary body', async () => {
            const handler = await runAndGetMessageHandler(binaryResponse);

            handler({ command: 'copyBody' });

            expect(vscode.env.clipboard.writeText).toHaveBeenCalledWith('/downloads/id/logo.png');
        });

        test('openBody does nothing for a text body', async () => {
            const handler = await runAndGetMessageHandler();

            handler({ command: 'openBody' });

            expect(vscode.commands.executeCommand).not.toHaveBeenCalledWith('vscode.open', expect.anything());
        });

        test('runs the request writing bodies to their output', async () => {
            await runAndGetMessageHandler();

            expect(cliService.executeRequest).toHaveBeenCalledWith(expect.objectContaining({ writeOutput: true }));
        });

        test('runs the request with the downloads folder of the extension storage', async () => {
            await runAndGetMessageHandler();

            expect(cliService.executeRequest).toHaveBeenCalledWith(expect.objectContaining({
                downloadDir: path.join(STORAGE_DIR, 'downloads')
            }));
        });
    });

    describe('clearDownloads', () => {
        const downloads = path.join(os.tmpdir(), 'rq-clear-downloads-test');
        const old = path.join(downloads, 'old');
        const recent = path.join(downloads, 'recent');

        beforeEach(async () => {
            await fs.promises.rm(downloads, { recursive: true, force: true });
            await fs.promises.mkdir(old, { recursive: true });
            await fs.promises.mkdir(recent, { recursive: true });
            const twoDaysAgo = new Date(Date.now() - 2 * 24 * 60 * 60 * 1000);
            await fs.promises.utimes(old, twoDaysAgo, twoDaysAgo);
        });

        afterAll(async () => {
            await fs.promises.rm(downloads, { recursive: true, force: true });
        });

        test('removes every download of a workspace', async () => {
            await clearDownloads(downloads, false);

            expect(fs.existsSync(downloads)).toBe(false);
        });

        test('keeps the recent downloads of the storage other windows share', async () => {
            await clearDownloads(downloads, true);

            expect([fs.existsSync(old), fs.existsSync(recent)]).toEqual([false, true]);
        });
    });

    describe('rq.runRequestWithVariables', () => {
        test('prompts for variables and runs request', async () => {
            const request = { name: 'var-req', endpoint: 'GET /', file: 'test.rq', request_file: 'test.rq', line: 0, character: 0 };
            const item = new RequestTreeItem('var-req', request, 0);

            (cliService.showRequest as jest.Mock).mockResolvedValue({ name: 'var-req', requiredVariables: [] });

            // Mock user input: var1=val1, var2=val2, then empty string to stop
            (vscode.window.showInputBox as jest.Mock)
                .mockResolvedValueOnce('var1=val1')
                .mockResolvedValueOnce('var2=val2')
                .mockResolvedValueOnce('');

            (cliService.executeRequest as jest.Mock).mockResolvedValue({ results: [{}] });

            await requestRunner.runRequestWithVariables(item, provider);

            expect(cliService.executeRequest).toHaveBeenCalledWith(expect.objectContaining({
                variables: { var1: 'val1', var2: 'val2' }
            }));
            expect(provider.setItemRunning).toHaveBeenCalledTimes(2);
            expect(provider.setItemRunning).toHaveBeenNthCalledWith(1, item, true);
            expect(provider.setItemRunning).toHaveBeenNthCalledWith(2, item, false);
        });

        test('cancels if input cancelled', async () => {
            const request = { name: 'cancel-req', endpoint: 'GET /', file: 'test.rq', request_file: 'test.rq', line: 0, character: 0 };
            const item = new RequestTreeItem('cancel-req', request, 0);

            (cliService.showRequest as jest.Mock).mockResolvedValue({ name: 'cancel-req', requiredVariables: [] });
            (vscode.window.showInputBox as jest.Mock).mockResolvedValue(undefined);

            await requestRunner.runRequestWithVariables(item, provider);

            expect(cliService.executeRequest).not.toHaveBeenCalled();
            expect(provider.setItemRunning).toHaveBeenCalledTimes(2);
            expect(provider.setItemRunning).toHaveBeenNthCalledWith(1, item, true);
            expect(provider.setItemRunning).toHaveBeenNthCalledWith(2, item, false);
        });

        test('prompts for required variables not yet supplied', async () => {
            const request = { name: 'req-req', endpoint: 'GET /', file: 'test.rq', request_file: 'test.rq', line: 0, character: 0 };
            const item = new RequestTreeItem('req-req', request, 0);

            (cliService.showRequest as jest.Mock).mockResolvedValue({ name: 'req-req', requiredVariables: ['user_id'] });

            // user input flow: empty string stops collectUserVariables, then required prompt supplies user_id
            (vscode.window.showInputBox as jest.Mock)
                .mockResolvedValueOnce('')       // collectUserVariables: stop immediately
                .mockResolvedValueOnce('42');    // collectRequiredVariables: user_id

            (cliService.executeRequest as jest.Mock).mockResolvedValue({ results: [{}] });

            await requestRunner.runRequestWithVariables(item, provider);

            expect(cliService.executeRequest).toHaveBeenCalledWith(expect.objectContaining({
                variables: { user_id: '42' }
            }));
        });

        test('clears loading state when execution throws', async () => {
            const request = { name: 'throw-req', endpoint: 'GET /', file: 'test.rq', request_file: 'test.rq', line: 0, character: 0 };
            const item = new RequestTreeItem('throw-req', request, 0);

            (cliService.showRequest as jest.Mock).mockResolvedValue({ name: 'throw-req', requiredVariables: [] });
            (vscode.window.showInputBox as jest.Mock).mockResolvedValue('');
            (cliService.executeRequest as jest.Mock).mockRejectedValue(new Error('CLI crashed'));

            await requestRunner.runRequestWithVariables(item, provider);

            expect(vscode.window.showErrorMessage).not.toHaveBeenCalled();
            expect(vscode.window.createWebviewPanel).toHaveBeenCalled();
            expect(webviewGenerator.getErrorWebviewContent).toHaveBeenCalledWith(
                expect.anything(),
                'throw-req',
                'CLI crashed',
                expect.anything()
            );
            expect(provider.setItemRunning).toHaveBeenCalledTimes(2);
            expect(provider.setItemRunning).toHaveBeenNthCalledWith(1, item, true);
            expect(provider.setItemRunning).toHaveBeenNthCalledWith(2, item, false);
        });
    });
    describe('cancellation', () => {
        function makeItem(name: string) {
            return new RequestTreeItem(name, { name, endpoint: 'GET /', file: 'test.rq', request_file: 'test.rq', line: 0, character: 0 }, 0);
        }

        test('passes a cancellation token to executeRequest', async () => {
            (cliService.showRequest as jest.Mock).mockResolvedValue({ name: 'test-req', requiredVariables: [] });

            await requestRunner.runRequest(makeItem('test-req'), provider);

            expect(cliService.executeRequest).toHaveBeenCalledWith(expect.objectContaining({
                cancellation: expect.objectContaining({ isCancellationRequested: false })
            }));
        });

        test('sets and clears the running context key', async () => {
            (cliService.showRequest as jest.Mock).mockResolvedValue({ name: 'test-req', requiredVariables: [] });

            await requestRunner.runRequest(makeItem('test-req'), provider);

            expect(vscode.commands.executeCommand).toHaveBeenCalledWith('setContext', 'rq.requestRunning', true);
            expect(vscode.commands.executeCommand).toHaveBeenCalledWith('setContext', 'rq.requestRunning', false);
        });

        test('refuses to start a second request while one is running', async () => {
            (cliService.showRequest as jest.Mock).mockResolvedValue({ name: 'test-req', requiredVariables: [] });
            (cliService.executeRequest as jest.Mock).mockImplementation(() => new Promise(() => {}));

            const first = requestRunner.runRequest(makeItem('test-req'), provider);
            await new Promise(resolve => setImmediate(resolve));
            await requestRunner.runRequest(makeItem('other-req'), provider);

            expect(cliService.executeRequest).toHaveBeenCalledTimes(1);
            expect(vscode.window.showWarningMessage).toHaveBeenCalledWith(
                expect.stringContaining('already running')
            );
            expect(requestRunner.isExecuting()).toBe(true);
            void first;
        });

        test('cancelActiveExecution marks the token passed to executeRequest', async () => {
            (cliService.showRequest as jest.Mock).mockResolvedValue({ name: 'test-req', requiredVariables: [] });
            (cliService.executeRequest as jest.Mock).mockImplementation(() => new Promise(() => {}));

            const pending = requestRunner.runRequest(makeItem('test-req'), provider);
            await new Promise(resolve => setImmediate(resolve));
            requestRunner.cancelActiveExecution();

            const { cancellation } = (cliService.executeRequest as jest.Mock).mock.calls[0][0];
            expect(cancellation.isCancellationRequested).toBe(true);
            void pending;
        });

        test('does not open an error panel when the run is cancelled', async () => {
            (cliService.showRequest as jest.Mock).mockResolvedValue({ name: 'test-req', requiredVariables: [] });
            (cliService.executeRequest as jest.Mock).mockRejectedValue(new Error('Cancelled by user'));

            await requestRunner.runRequest(makeItem('test-req'), provider);

            expect(webviewGenerator.getErrorWebviewContent).not.toHaveBeenCalled();
            expect(requestRunner.isExecuting()).toBe(false);
        });

        test('aborts the OAuth sign-in once the run is cancelled', async () => {
            const pendingAuth = { name: 'my-auth', auth_type: 'oauth2_authorization_code', fields: {}, file: 'test.rq', line: 0, character: 0, token_required: true };
            (cliService.showRequest as jest.Mock).mockResolvedValue({ name: 'test-req', requiredVariables: [] });
            (auth.performOAuth2Flow as jest.Mock).mockImplementation((_auth, oauthProvider: OAuthProvider) => new Promise((_, reject) => {
                const { signal } = (oauthProvider as unknown as { ui: { signal: AbortSignal } }).ui;
                signal.addEventListener('abort', () => reject(new Error('This operation was aborted')));
            }));
            let failure: unknown;
            (cliService.executeRequest as jest.Mock).mockImplementation(async (options: cliService.ExecuteRequestOptions) => {
                try {
                    await options.acquireToken?.(pendingAuth);
                } catch (err) {
                    failure = err;
                    throw err;
                }
                return { results: [{}] };
            });

            const running = requestRunner.runRequest(makeItem('test-req'), provider);
            await new Promise(resolve => setImmediate(resolve));
            requestRunner.cancelActiveExecution();
            await running;

            expect([(failure as Error).message, requestRunner.isExecuting()]).toEqual(['Cancelled by user', false]);
        });

        test('clears the running state on the tree item after cancelling', async () => {
            const item = makeItem('test-req');
            (cliService.showRequest as jest.Mock).mockResolvedValue({ name: 'test-req', requiredVariables: [] });
            (cliService.executeRequest as jest.Mock).mockRejectedValue(new Error('Cancelled by user'));

            await requestRunner.runRequest(item, provider);

            expect(provider.setItemRunning).toHaveBeenNthCalledWith(2, item, false);
        });
    });

    describe('results tabs', () => {
        let panels: any[];

        function makeItem(name: string) {
            return new RequestTreeItem(name, { name, endpoint: 'GET /', file: 'test.rq', request_file: 'test.rq', line: 0, character: 0 }, 0);
        }

        function useTabMode(mode: string) {
            (vscode.workspace.getConfiguration as jest.Mock).mockReturnValue({
                get: jest.fn().mockReturnValue(mode)
            });
        }

        function respondWith(body: string) {
            (cliService.executeRequest as jest.Mock).mockResolvedValueOnce({
                results: [{
                    status: 200,
                    body,
                    elapsed_ms: 1,
                    method: 'GET',
                    url: 'http://localhost',
                    response_headers: {},
                    request_headers: {}
                }],
                stderr: ''
            });
        }

        function messageHandler(panel: any): (message: any) => void {
            return panel.webview.onDidReceiveMessage.mock.calls[0][0];
        }

        async function settle() {
            for (let i = 0; i < 10; i++) {
                await new Promise(resolve => setImmediate(resolve));
            }
        }

        beforeEach(() => {
            panels = [];
            (vscode.window.createWebviewPanel as jest.Mock).mockImplementation((_viewType: string, title: string) => {
                const panel = {
                    webview: { html: '', onDidReceiveMessage: jest.fn(), postMessage: jest.fn() },
                    reveal: jest.fn(),
                    onDidDispose: jest.fn(),
                    title
                };
                panels.push(panel);
                return panel;
            });
            (cliService.showRequest as jest.Mock).mockResolvedValue({ name: 'req', requiredVariables: [] });
        });

        afterEach(() => {
            (vscode.workspace.getConfiguration as jest.Mock).mockReturnValue({
                get: jest.fn().mockReturnValue(false)
            });
        });

        test('single mode shows every request in one tab', async () => {
            useTabMode('single');
            respondWith('{"a":1}');
            respondWith('{"b":1}');

            await requestRunner.runRequest(makeItem('a'), provider);
            await requestRunner.runRequest(makeItem('b'), provider);

            expect(panels).toHaveLength(1);
            expect(panels[0].title).toBe('RQ: b');
        });

        test('perRequest mode opens one tab per request', async () => {
            useTabMode('perRequest');
            respondWith('{"a":1}');
            respondWith('{"b":1}');
            respondWith('{"a":2}');

            await requestRunner.runRequest(makeItem('a'), provider);
            await requestRunner.runRequest(makeItem('b'), provider);
            await requestRunner.runRequest(makeItem('a'), provider);

            expect(panels.map(panel => panel.title)).toEqual(['RQ: a', 'RQ: b']);
        });

        test('perExecution mode opens a tab per run', async () => {
            useTabMode('perExecution');
            respondWith('{"a":1}');
            respondWith('{"a":2}');

            await requestRunner.runRequest(makeItem('a'), provider);
            await requestRunner.runRequest(makeItem('a'), provider);

            expect(panels).toHaveLength(2);
        });

        test('run again repeats the request of the tab it is clicked in', async () => {
            useTabMode('perRequest');
            respondWith('{"a":1}');
            respondWith('{"b":1}');
            respondWith('{"a":2}');
            await requestRunner.runRequest(makeItem('a'), provider);
            await requestRunner.runRequest(makeItem('b'), provider);

            messageHandler(panels[0])({ command: 'runAgain' });
            await settle();

            expect(cliService.executeRequest).toHaveBeenLastCalledWith(expect.objectContaining({ requestName: 'a' }));
        });

        test('run again in perExecution mode refreshes its own tab', async () => {
            useTabMode('perExecution');
            respondWith('{"a":1}');
            respondWith('{"a":2}');
            await requestRunner.runRequest(makeItem('a'), provider);

            messageHandler(panels[0])({ command: 'runAgain' });
            await settle();

            expect(cliService.executeRequest).toHaveBeenCalledTimes(2);
            expect(panels).toHaveLength(1);
        });

        test('copy body copies the body of the tab it is clicked in', async () => {
            useTabMode('perRequest');
            respondWith('{"a":1}');
            respondWith('{"b":1}');
            await requestRunner.runRequest(makeItem('a'), provider);
            await requestRunner.runRequest(makeItem('b'), provider);

            messageHandler(panels[0])({ command: 'copyBody' });

            expect(vscode.env.clipboard.writeText).toHaveBeenCalledWith('{"a":1}');
        });

        test('execution state is posted only to the running tab', async () => {
            useTabMode('perRequest');
            respondWith('{"a":1}');
            respondWith('{"b":1}');
            respondWith('{"a":2}');
            await requestRunner.runRequest(makeItem('a'), provider);
            await requestRunner.runRequest(makeItem('b'), provider);
            panels.forEach(panel => panel.webview.postMessage.mockClear());

            await requestRunner.runRequest(makeItem('a'), provider);

            expect(panels[0].webview.postMessage).toHaveBeenCalledWith({ command: 'executionState', running: true });
            expect(panels[1].webview.postMessage).not.toHaveBeenCalled();
        });

        test('a cancelled run keeps the body of the result its tab shows', async () => {
            useTabMode('perRequest');
            respondWith('{"a":1}');
            (cliService.executeRequest as jest.Mock).mockRejectedValueOnce(new Error('Cancelled by user'));
            await requestRunner.runRequest(makeItem('a'), provider);
            await requestRunner.runRequest(makeItem('a'), provider);

            messageHandler(panels[0])({ command: 'copyBody' });

            expect(vscode.env.clipboard.writeText).toHaveBeenCalledWith('{"a":1}');
        });

        test('run again after a cancelled run repeats the request its tab shows', async () => {
            useTabMode('single');
            respondWith('{"a":1}');
            (cliService.executeRequest as jest.Mock).mockRejectedValueOnce(new Error('Cancelled by user'));
            respondWith('{"a":2}');
            await requestRunner.runRequest(makeItem('a'), provider);
            await requestRunner.runRequest(makeItem('b'), provider);

            messageHandler(panels[0])({ command: 'runAgain' });
            await settle();

            expect(cliService.executeRequest).toHaveBeenLastCalledWith(expect.objectContaining({ requestName: 'a' }));
        });

        test('copy body works while the same tab is running again', async () => {
            useTabMode('perRequest');
            respondWith('{"a":1}');
            await requestRunner.runRequest(makeItem('a'), provider);
            (cliService.executeRequest as jest.Mock).mockImplementationOnce(() => new Promise(() => {}));
            void requestRunner.runRequest(makeItem('a'), provider);
            await settle();

            messageHandler(panels[0])({ command: 'copyBody' });

            expect(vscode.env.clipboard.writeText).toHaveBeenCalledWith('{"a":1}');
        });

        test('copy body keeps the shown body while the next response is rendering', async () => {
            useTabMode('perRequest');
            respondWith('{"a":1}');
            respondWith('{"a":2}');
            await requestRunner.runRequest(makeItem('a'), provider);
            (webviewGenerator.getWebviewContent as jest.Mock).mockImplementationOnce(() => new Promise(() => {}));
            void requestRunner.runRequest(makeItem('a'), provider);
            await settle();

            messageHandler(panels[0])({ command: 'copyBody' });

            expect(vscode.env.clipboard.writeText).toHaveBeenCalledWith('{"a":1}');
        });

        test('copy body keeps the shown body while an error is rendering', async () => {
            useTabMode('perRequest');
            respondWith('{"a":1}');
            (cliService.executeRequest as jest.Mock).mockRejectedValueOnce(new Error('boom'));
            await requestRunner.runRequest(makeItem('a'), provider);
            (webviewGenerator.getErrorWebviewContent as jest.Mock).mockImplementationOnce(() => new Promise(() => {}));
            void requestRunner.runRequest(makeItem('a'), provider);
            await settle();

            messageHandler(panels[0])({ command: 'copyBody' });

            expect(vscode.env.clipboard.writeText).toHaveBeenCalledWith('{"a":1}');
        });

        test('cancel from another tab leaves the running request alone', async () => {
            useTabMode('perRequest');
            respondWith('{"a":1}');
            await requestRunner.runRequest(makeItem('a'), provider);
            (cliService.executeRequest as jest.Mock).mockImplementationOnce(() => new Promise(() => {}));
            void requestRunner.runRequest(makeItem('b'), provider);
            await settle();

            messageHandler(panels[0])({ command: 'cancel' });

            const { cancellation } = (cliService.executeRequest as jest.Mock).mock.calls[1][0];
            expect(cancellation.isCancellationRequested).toBe(false);
        });

        test('cancel from the running tab cancels its request', async () => {
            useTabMode('perRequest');
            respondWith('{"a":1}');
            await requestRunner.runRequest(makeItem('a'), provider);
            (cliService.executeRequest as jest.Mock).mockImplementationOnce(() => new Promise(() => {}));
            void requestRunner.runRequest(makeItem('a'), provider);
            await settle();

            messageHandler(panels[0])({ command: 'cancel' });

            const { cancellation } = (cliService.executeRequest as jest.Mock).mock.calls[1][0];
            expect(cancellation.isCancellationRequested).toBe(true);
        });

        test('run again uses the environment selected now', async () => {
            useTabMode('perRequest');
            respondWith('{"a":1}');
            respondWith('{"a":2}');
            requestRunner.registerCommands(provider);
            await requestRunner.runRequest(makeItem('a'), provider);
            (provider.getSelectedEnvironment as jest.Mock).mockReturnValue('prod');

            messageHandler(panels[0])({ command: 'runAgain' });
            await settle();

            expect(cliService.executeRequest).toHaveBeenLastCalledWith(expect.objectContaining({ environment: 'prod' }));
        });

        function respondWithView(viewPath: string) {
            (cliService.executeRequest as jest.Mock).mockResolvedValueOnce({
                results: [{
                    status: 200,
                    body: '{"a":1}',
                    elapsed_ms: 1,
                    method: 'GET',
                    url: 'http://localhost',
                    response_headers: {},
                    request_headers: {},
                    view: { path: viewPath }
                }],
                stderr: ''
            });
        }

        function saveHandler(): (document: any) => Promise<void> {
            return (vscode.workspace.onDidSaveTextDocument as jest.Mock).mock.calls[0][0];
        }

        function viewUpdates(panel: any): unknown[] {
            return panel.webview.postMessage.mock.calls.map((call: any[]) => call[0]).filter((message: any) => message.command === 'updateView');
        }

        function resolveViewTo(view: { path: string; error?: string }) {
            (cliService.showRequest as jest.Mock).mockResolvedValue({ name: 'req', requiredVariables: [], view });
            (webviewGenerator.getViewPaneContent as jest.Mock).mockResolvedValue('<iframe>edited view</iframe>');
        }

        test('saving the view sends the new view to the panel that shows it', async () => {
            requestRunner.registerCommands(provider);
            respondWithView('/w/views/orders.html');
            await requestRunner.runRequest(makeItem('a'), provider);
            resolveViewTo({ path: '/w/views/orders.html' });

            saveHandler()({ uri: { fsPath: '/w/views/orders.html' } });
            await settle();

            expect(viewUpdates(panels[0])).toEqual([{ command: 'updateView', html: '<iframe>edited view</iframe>' }]);
        });

        test('saving the view leaves the rest of the panel as it was', async () => {
            requestRunner.registerCommands(provider);
            respondWithView('/w/views/orders.html');
            await requestRunner.runRequest(makeItem('a'), provider);
            resolveViewTo({ path: '/w/views/orders.html' });

            saveHandler()({ uri: { fsPath: '/w/views/orders.html' } });
            await settle();

            expect(panels[0].webview.html).toBe('<html></html>');
        });

        test('saving the view matches its path however it is spelled', async () => {
            requestRunner.registerCommands(provider);
            respondWithView('/w/views/../views/orders.html');
            await requestRunner.runRequest(makeItem('a'), provider);
            resolveViewTo({ path: '/w/views/orders.html' });

            saveHandler()({ uri: { fsPath: '/w/views/orders.html' } });
            await settle();

            expect(viewUpdates(panels[0])).toHaveLength(1);
        });

        test('saving another file sends nothing', async () => {
            requestRunner.registerCommands(provider);
            respondWithView('/w/views/orders.html');
            await requestRunner.runRequest(makeItem('a'), provider);
            resolveViewTo({ path: '/w/views/orders.html' });

            saveHandler()({ uri: { fsPath: '/w/views/other.html' } });
            await settle();

            expect(viewUpdates(panels[0])).toEqual([]);
        });

        test('saving the view leaves alone a panel whose request is running', async () => {
            requestRunner.registerCommands(provider);
            respondWithView('/w/views/orders.html');
            await requestRunner.runRequest(makeItem('a'), provider);
            resolveViewTo({ path: '/w/views/orders.html' });
            (cliService.executeRequest as jest.Mock).mockImplementationOnce(() => new Promise(() => {}));
            void requestRunner.runRequest(makeItem('a'), provider);
            await settle();

            saveHandler()({ uri: { fsPath: '/w/views/orders.html' } });
            await settle();

            expect(viewUpdates(panels[0])).toEqual([]);
        });

        test('a refresh renders the view where rq-lib resolves it now', async () => {
            requestRunner.registerCommands(provider);
            respondWithView('/w/views/orders.html');
            await requestRunner.runRequest(makeItem('a'), provider);
            resolveViewTo({ path: '/w/views/orders.html', error: 'views is a symbolic link that leads outside the source folder /w' });

            saveHandler()({ uri: { fsPath: '/w/views/orders.html' } });
            await settle();

            expect((webviewGenerator.getViewPaneContent as jest.Mock).mock.calls[0][1].view.error).toContain('symbolic link');
        });

        test('only the last of two overlapping refreshes reaches the panel', async () => {
            requestRunner.registerCommands(provider);
            respondWithView('/w/views/orders.html');
            await requestRunner.runRequest(makeItem('a'), provider);
            let resolveFirst: (details: unknown) => void = () => {};
            (cliService.showRequest as jest.Mock)
                .mockImplementationOnce(() => new Promise(resolve => { resolveFirst = resolve; }))
                .mockResolvedValueOnce({ name: 'req', requiredVariables: [], view: { path: '/w/views/orders.html' } });
            (webviewGenerator.getViewPaneContent as jest.Mock).mockResolvedValueOnce('<p>second</p>').mockResolvedValueOnce('<p>first</p>');

            saveHandler()({ uri: { fsPath: '/w/views/orders.html' } });
            await settle();
            saveHandler()({ uri: { fsPath: '/w/views/orders.html' } });
            await settle();
            resolveFirst({ name: 'req', requiredVariables: [], view: { path: '/w/views/orders.html' } });
            await settle();

            expect(viewUpdates(panels[0])).toEqual([{ command: 'updateView', html: '<p>second</p>' }]);
        });

        test('a theme change renders the view where rq-lib resolves it now', async () => {
            requestRunner.registerCommands(provider);
            respondWithView('/w/views/orders.html');
            await requestRunner.runRequest(makeItem('a'), provider);
            resolveViewTo({ path: '/w/views/orders.html', error: 'views is a symbolic link that leads outside the source folder /w' });

            (vscode.window.onDidChangeActiveColorTheme as jest.Mock).mock.calls[0][0]();
            await settle();

            expect((webviewGenerator.getViewPaneContent as jest.Mock).mock.calls[0][1].view.error).toContain('symbolic link');
        });

        test('saving the view under its real path refreshes a view reached through a link', async () => {
            const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'rq-view-link-'));
            fs.mkdirSync(path.join(workspace, 'real'));
            fs.writeFileSync(path.join(workspace, 'real', 'orders.html'), '<p></p>');
            fs.symlinkSync(path.join(workspace, 'real'), path.join(workspace, 'views'));
            try {
                requestRunner.registerCommands(provider);
                respondWithView(path.join(workspace, 'views', 'orders.html'));
                await requestRunner.runRequest(makeItem('a'), provider);
                resolveViewTo({ path: path.join(workspace, 'views', 'orders.html') });

                await saveHandler()({ uri: { fsPath: path.join(workspace, 'real', 'orders.html') } });
                await settle();

                expect(viewUpdates(panels[0])).toHaveLength(1);
            } finally {
                fs.rmSync(workspace, { recursive: true, force: true });
            }
        });

        test('open view shows the template at the line of its error', async () => {
            respondWithView('/w/views/orders.html');
            await requestRunner.runRequest(makeItem('a'), provider);

            messageHandler(panels[0])({ command: 'openView', line: 3 });
            await settle();

            expect(vscode.window.showTextDocument).toHaveBeenCalledWith(
                { fsPath: '/w/views/orders.html' },
                { selection: new vscode.Range(new vscode.Position(2, 0), new vscode.Position(2, 0)) }
            );
        });

        test('open view reports a template it cannot open', async () => {
            respondWithView('/w/views/orders.html');
            await requestRunner.runRequest(makeItem('a'), provider);
            (vscode.window.showTextDocument as jest.Mock).mockRejectedValueOnce(new Error('file not found'));

            messageHandler(panels[0])({ command: 'openView', line: 3 });
            await settle();

            expect(vscode.window.showErrorMessage).toHaveBeenCalledWith('Cannot open view /w/views/orders.html: file not found');
        });

        test('an error is shown in the tab of the failing request', async () => {
            useTabMode('perRequest');
            respondWith('{"a":1}');
            (cliService.executeRequest as jest.Mock).mockRejectedValueOnce(new Error('boom'));
            await requestRunner.runRequest(makeItem('a'), provider);

            await requestRunner.runRequest(makeItem('b'), provider);

            expect(panels).toHaveLength(2);
            expect(panels[1].title).toBe('RQ: b');
            expect(panels[1].webview.html).toBe('<html>error</html>');
        });
    });
});

describe('confirmRequest', () => {
    const PREPARED = { name: 'users/delete', method: 'DELETE', url: 'https://api.example.com/users/1', headers: [], confirmation_required: true, agent_confirmation_required: true, secret_values: [] };

    beforeEach(() => jest.clearAllMocks());

    test('asks with a modal naming the method, url and environment', async () => {
        (vscode.window.showWarningMessage as jest.Mock).mockResolvedValue(undefined);

        await confirmRequest(PREPARED, 'production');

        expect(vscode.window.showWarningMessage).toHaveBeenCalledWith(
            "Run DELETE https://api.example.com/users/1 against the 'production' environment?",
            expect.objectContaining({ modal: true }),
            'Run'
        );
    });

    test('confirms when the user picks Run', async () => {
        (vscode.window.showWarningMessage as jest.Mock).mockResolvedValue('Run');
        expect(await confirmRequest(PREPARED)).toBe(true);
    });

    test('does not confirm when the user dismisses the modal', async () => {
        (vscode.window.showWarningMessage as jest.Mock).mockResolvedValue(undefined);
        expect(await confirmRequest(PREPARED)).toBe(false);
    });
});
