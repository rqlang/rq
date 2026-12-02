import * as https from 'https';
import * as fs from 'fs';

const mockPrepareRequest = jest.fn();
const mockSetDebugLogging = jest.fn();
const mockListVariableRefs = jest.fn();
const mockGetRequiredVariable = jest.fn();
const mockListEnvironments = jest.fn();
const mockListAuth = jest.fn();
const mockAuthFields = jest.fn();
const mockGetRequestDetails = jest.fn();
const mockRouteResponseBody = jest.fn();
const mockLogSentRequest = jest.fn();
const mockLogReceivedResponse = jest.fn();

jest.mock('../src/wasm/rq_wasm', () => ({
    prepare_request: mockPrepareRequest,
    set_debug_logging: mockSetDebugLogging,
    list_variable_refs: mockListVariableRefs,
    get_required_variable: mockGetRequiredVariable,
    list_environments: mockListEnvironments,
    list_auth: mockListAuth,
    auth_fields: mockAuthFields,
    get_request_details: mockGetRequestDetails,
    route_response_body: mockRouteResponseBody,
    log_sent_request: mockLogSentRequest,
    log_received_response: mockLogReceivedResponse,
}), { virtual: true });

const mockBuildSecretsMap = jest.fn(async () => JSON.stringify({ env_file: null, os_vars: [] }));

jest.mock('../src/utils', () => ({
    ...jest.requireActual('../src/utils'),
    buildSecretsMap: mockBuildSecretsMap,
}));

jest.mock('fs', () => ({
    ...jest.createMockFromModule<typeof import('fs')>('fs'),
    promises: { mkdir: jest.fn(), writeFile: jest.fn(), lstat: jest.fn(async () => { throw new Error('ENOENT'); }) },
}));
jest.mock('https');

import * as vscode from 'vscode';
import { authFields, executeRequest, listAuthConfigsWithErrors, listEnvironments, listEnvironmentsWithErrors, setDebugLogging, showRequest, requiredVariable, varRefs } from '../src/rqClient';

const BASE_PREPARED = {
    name: 'test-req',
    url: 'https://example.com/api',
    method: 'GET',
    headers: [] as [string, string][],
    body: null as string | null,
    timeout_ms: null as number | null,
    auth: null as unknown,
    confirmation_required: false,
};

const PENDING_AUTH = {
    name: 'login',
    auth_type: 'oauth2_authorization_code',
    fields: { client_id: 'app' },
    file: '/tmp/project/auth.rq',
    line: 0,
    character: 0,
    token_required: true,
};

function prepared(overrides: Partial<typeof BASE_PREPARED> & Record<string, unknown> = {}): string {
    return JSON.stringify({ ...BASE_PREPARED, ...overrides });
}

function makeHttpsMock(statusCode = 200, body = Buffer.from('{}')) {
    const mockResponse = {
        statusCode,
        headers: { 'content-type': 'application/json' },
        on: jest.fn(),
    };
    mockResponse.on.mockImplementation((event: string, cb: (...args: any[]) => void) => {
        if (event === 'data') cb(body);
        if (event === 'end') cb();
        return mockResponse;
    });
    const mockRequest = { on: jest.fn().mockReturnThis(), write: jest.fn().mockReturnThis(), end: jest.fn() };
    (https.request as jest.Mock).mockImplementation((_opts: any, cb: (res: any) => void) => {
        cb(mockResponse);
        return mockRequest;
    });
    return { mockResponse, mockRequest };
}

beforeEach(() => {
    jest.clearAllMocks();
    mockRouteResponseBody.mockReturnValue('{}');
    (fs.statSync as jest.Mock).mockReturnValue({ isDirectory: () => true });
    (fs.readdirSync as jest.Mock).mockReturnValue([]);
    (fs.readFileSync as jest.Mock).mockImplementation((p: string) => {
        if (String(p).endsWith('.env')) throw new Error('no .env');
        return '';
    });
});

describe('executeRequest', () => {
    describe('confirmation', () => {
        test('sends a request marked [confirm] once the user confirms it', async () => {
            mockPrepareRequest.mockReturnValue(prepared({ confirmation_required: true }));
            makeHttpsMock();

            await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project', confirm: async () => true });

            expect(https.request).toHaveBeenCalledTimes(1);
        });

        test('sends nothing when the user does not confirm a request marked [confirm]', async () => {
            mockPrepareRequest.mockReturnValue(prepared({ confirmation_required: true }));
            makeHttpsMock();

            await expect(executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project', confirm: async () => false }))
                .rejects.toThrow('Cancelled by user');
            expect(https.request).not.toHaveBeenCalled();
        });

        test('sends nothing for a request marked [confirm] when there is no one to ask', async () => {
            mockPrepareRequest.mockReturnValue(prepared({ confirmation_required: true }));
            makeHttpsMock();

            await expect(executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project' })).rejects.toThrow('Cancelled by user');
            expect(https.request).not.toHaveBeenCalled();
        });

        test('does not ask about an unmarked request', async () => {
            mockPrepareRequest.mockReturnValue(prepared());
            makeHttpsMock();
            const confirm = jest.fn(async () => true);

            await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project', confirm });

            expect(confirm).not.toHaveBeenCalled();
        });
    });

    describe('cancellation', () => {
        test('rejects without sending when cancellation was already requested', async () => {
            mockPrepareRequest.mockReturnValue(prepared());
            makeHttpsMock();

            await expect(executeRequest({
                requestName: 'test-req',
                sourceDirectory: '/tmp/project',
                cancellation: { isCancellationRequested: true, onCancellationRequested: () => ({ dispose: () => {} }) },
            })).rejects.toThrow('Cancelled by user');

            expect(https.request).not.toHaveBeenCalled();
        });

        test('destroys the in-flight request when cancellation fires', async () => {
            mockPrepareRequest.mockReturnValue(prepared());

            const listeners: (() => void)[] = [];
            const cancellation = {
                isCancellationRequested: false,
                onCancellationRequested: (listener: () => void) => {
                    listeners.push(listener);
                    return { dispose: () => {} };
                },
            };

            const handlers: Record<string, (err: Error) => void> = {};
            const mockRequest: any = {
                on: jest.fn().mockImplementation((event: string, cb: (err: Error) => void) => {
                    handlers[event] = cb;
                    return mockRequest;
                }),
                write: jest.fn().mockReturnThis(),
                end: jest.fn(),
                destroy: jest.fn().mockImplementation((err: Error) => handlers['error']?.(err)),
            };
            (https.request as jest.Mock).mockImplementation(() => mockRequest);

            const pending = executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project', cancellation });
            await new Promise(resolve => setImmediate(resolve));
            listeners.forEach(listener => listener());

            await expect(pending).rejects.toThrow('Cancelled by user');
            expect(mockRequest.destroy).toHaveBeenCalled();
        });

        test('disposes the cancellation subscription once the response completes', async () => {
            mockPrepareRequest.mockReturnValue(prepared());
            makeHttpsMock();
            const dispose = jest.fn();

            await executeRequest({
                requestName: 'test-req',
                sourceDirectory: '/tmp/project',
                cancellation: { isCancellationRequested: false, onCancellationRequested: () => ({ dispose }) },
            });

            expect(dispose).toHaveBeenCalled();
        });
    });

    describe('variable passing', () => {
        test('passes variables as key=value JSON array to prepare_request', async () => {
            mockPrepareRequest.mockReturnValue(prepared());
            makeHttpsMock();

            await executeRequest({
                requestName: 'test-req',
                sourceDirectory: '/tmp/project',
                variables: { userId: '123', name: 'Alice' },
            });

            expect(mockPrepareRequest).toHaveBeenCalledWith(
                expect.any(String),
                expect.any(String),
                '/tmp/project',
                'test-req',
                undefined,
                JSON.stringify(['userId=123', 'name=Alice']),
                undefined,
            );
        });

        test('passes undefined variables_json when no variables provided', async () => {
            mockPrepareRequest.mockReturnValue(prepared());
            makeHttpsMock();

            await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project' });

            expect(mockPrepareRequest).toHaveBeenCalledWith(
                expect.any(String),
                expect.any(String),
                '/tmp/project',
                'test-req',
                undefined,
                undefined,
                undefined,
            );
        });

        test('passes environment to prepare_request', async () => {
            mockPrepareRequest.mockReturnValue(prepared());
            makeHttpsMock();

            await executeRequest({
                requestName: 'test-req',
                sourceDirectory: '/tmp/project',
                environment: 'production',
            });

            expect(mockPrepareRequest).toHaveBeenCalledWith(
                expect.any(String),
                expect.any(String),
                '/tmp/project',
                'test-req',
                'production',
                undefined,
                undefined,
            );
        });
    });

    describe('source', () => {
        test('prepares the request in the opened folder, scoped to the file that declares it', async () => {
            mockPrepareRequest.mockReturnValue(prepared());
            makeHttpsMock();

            await executeRequest({
                requestName: 'test-req',
                sourceDirectory: '/tmp/project',
                sourceFile: '/tmp/project/sub/main.rq',
            });

            const call = mockPrepareRequest.mock.calls[0];
            expect([call[2], call[6]]).toEqual(['/tmp/project', '/tmp/project/sub/main.rq']);
        });

        test('sends no files of its own so rq reads the opened folder from disk', async () => {
            mockPrepareRequest.mockReturnValue(prepared());
            makeHttpsMock();

            await executeRequest({
                requestName: 'test-req',
                sourceDirectory: '/tmp/project',
                sourceFile: '/tmp/project/sub/main.rq',
            });

            expect(mockPrepareRequest.mock.calls[0][0]).toBe('{}');
        });

        test('runs the saved file even when the open request file has unsaved edits', async () => {
            mockPrepareRequest.mockReturnValue(prepared());
            makeHttpsMock();
            (vscode.workspace as any).textDocuments = [
                { languageId: 'rq', isDirty: true, isUntitled: false, uri: { fsPath: '/tmp/project/sub/main.rq' }, getText: () => 'rq test_req("http://edited");' },
            ];

            try {
                await executeRequest({
                    requestName: 'test-req',
                    sourceDirectory: '/tmp/project',
                    sourceFile: '/tmp/project/sub/main.rq',
                });
            } finally {
                (vscode.workspace as any).textDocuments = [];
            }

            expect(mockPrepareRequest.mock.calls[0][0]).toBe('{}');
        });

        test('reads secrets from the opened folder, not from the request file', async () => {
            mockPrepareRequest.mockReturnValue(prepared());
            makeHttpsMock();

            await executeRequest({
                requestName: 'test-req',
                sourceDirectory: '/tmp/project',
                sourceFile: '/tmp/project/sub/main.rq',
            });

            expect(mockBuildSecretsMap).toHaveBeenCalledWith('/tmp/project');
        });
    });

    describe('prepared request', () => {
        test('sends the headers prepared by rq-lib without adding any', async () => {
            mockPrepareRequest.mockReturnValue(prepared({
                method: 'POST',
                body: '{"key":"value"}',
                headers: [['user-agent', 'rq/1.0.0'], ['x-custom', 'yes']],
            }));
            makeHttpsMock();

            await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project' });

            const callArgs = (https.request as jest.Mock).mock.calls[0][0];
            expect(callArgs.headers).toEqual({
                'user-agent': 'rq/1.0.0',
                'x-custom': 'yes',
                'content-length': '15',
            });
        });

        test('hands the sent request to rq-lib for its debug trace', async () => {
            mockPrepareRequest.mockReturnValue(prepared({
                method: 'POST',
                body: '{"key":"value"}',
                headers: [['x-api-key', 'abc123']],
            }));
            makeHttpsMock();

            await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project' });

            const [method, , headersJson, body] = mockLogSentRequest.mock.calls[0];
            expect([method, JSON.parse(headersJson), body]).toEqual(['POST', [['x-api-key', 'abc123']], '{"key":"value"}']);
        });

        test('hands the received response to rq-lib for its debug trace', async () => {
            mockPrepareRequest.mockReturnValue(prepared());
            makeHttpsMock();

            await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project' });

            const [status, headersJson] = mockLogReceivedResponse.mock.calls[0];
            expect([status, JSON.parse(headersJson)]).toEqual([200, { 'content-type': 'application/json' }]);
        });

        test('sends every value of a repeated header', async () => {
            mockPrepareRequest.mockReturnValue(prepared({
                headers: [['Accept', 'text/plain'], ['accept', 'application/json']],
            }));
            makeHttpsMock();

            await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project' });

            const callArgs = (https.request as jest.Mock).mock.calls[0][0];
            expect(callArgs.headers.Accept).toEqual(['text/plain', 'application/json']);
        });

        test('reports the values of a repeated header joined', async () => {
            mockPrepareRequest.mockReturnValue(prepared({
                headers: [['Accept', 'text/plain'], ['accept', 'application/json']],
            }));
            makeHttpsMock();

            const target = await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project' });

            expect(target.results[0].request_headers.Accept).toBe('text/plain, application/json');
        });
    });

    describe('response body', () => {
        const BINARY = Buffer.from([0x89, 0x50, 0x00, 0xff]);

        test('asks rq-lib whether the raw bytes are binary, with the download folder', async () => {
            mockPrepareRequest.mockReturnValue(prepared());
            makeHttpsMock(200, BINARY);

            await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project', downloadDir: '/downloads' });

            expect(mockRouteResponseBody).toHaveBeenCalledWith('{"content-type":"application/json"}', BINARY, 'test-req', 200, undefined, '/downloads');
        });

        test('decodes a text body as UTF-8', async () => {
            mockPrepareRequest.mockReturnValue(prepared());
            makeHttpsMock(200, Buffer.from('héllo'));

            const target = await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project' });

            expect([target.results[0].body, target.results[0].body_file]).toEqual(['héllo', undefined]);
        });

        test('writes a binary body to the path rq-lib chose and leaves the text empty', async () => {
            mockPrepareRequest.mockReturnValue(prepared());
            mockRouteResponseBody.mockReturnValue(JSON.stringify({ file: { media_type: 'image/png', file_name: 'test-req.png', size: 4, binary: true, path: '/downloads/id/test-req.png' } }));
            makeHttpsMock(200, BINARY);

            const target = await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project', downloadDir: '/downloads' });

            expect(fs.promises.mkdir).toHaveBeenCalledWith('/downloads/id', { recursive: true });
            expect(fs.promises.writeFile).toHaveBeenCalledWith('/downloads/id/test-req.png', BINARY);
            expect(target.results[0].body).toBe('');
            expect(target.results[0].body_file?.path).toBe('/downloads/id/test-req.png');
        });

        test('returns the response with the reason when the binary body cannot be written', async () => {
            mockPrepareRequest.mockReturnValue(prepared());
            mockRouteResponseBody.mockReturnValue(JSON.stringify({ file: { media_type: 'image/png', file_name: 'test-req.png', size: 4, binary: true, path: '/downloads/id/test-req.png' } }));
            (fs.promises.writeFile as jest.Mock).mockRejectedValueOnce(new Error('ENAMETOOLONG'));
            makeHttpsMock(200, BINARY);

            const target = await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project', downloadDir: '/downloads' });

            expect([target.results[0].status, target.results[0].body_file]).toEqual([200, { media_type: 'image/png', file_name: 'test-req.png', size: 4, binary: true, save_error: 'ENAMETOOLONG' }]);
        });

        test('never writes a body through a symbolic link', async () => {
            mockPrepareRequest.mockReturnValue(prepared());
            mockRouteResponseBody.mockReturnValue(JSON.stringify({ file: { media_type: 'image/png', file_name: 'test-req.png', size: 4, binary: true, path: '/repo/dl/test-req.png' } }));
            (fs.promises.lstat as jest.Mock).mockResolvedValueOnce({ isSymbolicLink: () => true });
            makeHttpsMock(200, BINARY);

            const target = await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project', downloadDir: '/downloads' });

            expect(target.results[0].body_file?.save_error).toBe('/repo/dl/test-req.png is a symbolic link, which output never writes through');
            expect(fs.promises.writeFile).not.toHaveBeenCalled();
        });

        test('does not write a binary body without a download folder', async () => {
            mockPrepareRequest.mockReturnValue(prepared());
            mockRouteResponseBody.mockReturnValue(JSON.stringify({ file: { media_type: 'image/png', file_name: 'test-req.png', size: 4, binary: true } }));
            makeHttpsMock(200, BINARY);

            const target = await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project' });

            expect(fs.promises.writeFile).not.toHaveBeenCalled();
            expect(target.results[0].body_file?.size).toBe(4);
        });

        const OUTPUT = { path: '/tmp/project/out/users.json', is_folder: false, applies_to_every_body: true };

        test('passes the prepared output to rq-lib when the caller writes it', async () => {
            mockPrepareRequest.mockReturnValue(prepared({ output: OUTPUT }));
            makeHttpsMock(200, BINARY);

            await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project', downloadDir: '/downloads', writeOutput: true });

            expect(mockRouteResponseBody).toHaveBeenCalledWith(expect.any(String), BINARY, 'test-req', 200, JSON.stringify(OUTPUT), '/downloads');
        });

        test('ignores the output unless the caller writes it, even when it saves bodies', async () => {
            mockPrepareRequest.mockReturnValue(prepared({ output: OUTPUT }));
            makeHttpsMock(200, BINARY);

            await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project', downloadDir: '/downloads' });

            expect(mockRouteResponseBody).toHaveBeenCalledWith(expect.any(String), BINARY, 'test-req', 200, undefined, '/downloads');
        });

        test('writes a text body to its output and leaves the text empty', async () => {
            const json = Buffer.from('{}');
            mockPrepareRequest.mockReturnValue(prepared({ output: OUTPUT }));
            mockRouteResponseBody.mockReturnValue(JSON.stringify({ file: { media_type: 'application/json', file_name: 'test-req.json', size: 2, binary: false, path: OUTPUT.path } }));
            makeHttpsMock(200, json);

            const target = await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project', downloadDir: '/downloads', writeOutput: true });

            expect(target.results[0].body).toBe('');
            expect(fs.promises.writeFile).toHaveBeenCalledWith(OUTPUT.path, json);
        });

        test('shows a text body whose output file could not be written, with the reason', async () => {
            mockPrepareRequest.mockReturnValue(prepared({ output: OUTPUT }));
            mockRouteResponseBody.mockReturnValue(JSON.stringify({ file: { media_type: 'application/json', file_name: 'test-req.json', size: 2, binary: false, path: OUTPUT.path } }));
            (fs.promises.writeFile as jest.Mock).mockRejectedValueOnce(new Error('EROFS'));
            makeHttpsMock(201, Buffer.from('{}'));

            const target = await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project', downloadDir: '/downloads', writeOutput: true });

            expect([target.results[0].body, target.results[0].body_file, target.results[0].output_skipped]).toEqual(['{}', undefined, { path: OUTPUT.path, reason: 'EROFS' }]);
        });

        test('reports why the body was not written to its output', async () => {
            const skipped = { path: OUTPUT.path, reason: 'the response status is 404' };
            mockPrepareRequest.mockReturnValue(prepared({ output: OUTPUT }));
            mockRouteResponseBody.mockReturnValue(JSON.stringify({ output_skipped: skipped }));
            makeHttpsMock(404, Buffer.from('missing'));

            const target = await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project', downloadDir: '/downloads', writeOutput: true });

            expect([target.results[0].body, target.results[0].output_skipped]).toEqual(['missing', skipped]);
        });
    });

    describe('auth', () => {
        test('prepares again with the acquired token when rq-lib asks for one', async () => {
            mockPrepareRequest
                .mockReturnValueOnce(prepared({ auth: PENDING_AUTH }))
                .mockReturnValueOnce(prepared({
                    headers: [['authorization', 'Bearer acquired']],
                    auth: { ...PENDING_AUTH, token_required: false },
                }));
            makeHttpsMock();

            await executeRequest({
                requestName: 'test-req',
                sourceDirectory: '/tmp/project',
                acquireToken: async () => 'acquired',
            });

            expect(mockPrepareRequest.mock.calls[1][5]).toBe(JSON.stringify(['auth_token=acquired']));
        });

        test('hands the selected environment to the token source', async () => {
            mockPrepareRequest.mockReturnValue(prepared({ auth: PENDING_AUTH }));
            makeHttpsMock();
            const acquireToken = jest.fn().mockResolvedValue('acquired');

            await executeRequest({
                requestName: 'test-req',
                sourceDirectory: '/tmp/project',
                environment: 'dev',
                acquireToken,
            });

            expect(acquireToken).toHaveBeenCalledWith(expect.objectContaining({ name: 'login', environment: 'dev' }));
        });

        test('does not ask for a token when rq-lib already applied one', async () => {
            mockPrepareRequest.mockReturnValue(prepared({
                headers: [['authorization', 'Bearer known']],
                auth: { ...PENDING_AUTH, token_required: false },
            }));
            makeHttpsMock();
            const acquireToken = jest.fn();

            await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project', acquireToken });

            expect(acquireToken).not.toHaveBeenCalled();
        });

        test('stops waiting for a token and sends nothing once the run is cancelled', async () => {
            mockPrepareRequest.mockReturnValue(prepared({ auth: PENDING_AUTH }));
            makeHttpsMock();
            const listeners: (() => void)[] = [];
            const cancellation = {
                isCancellationRequested: false,
                onCancellationRequested: (listener: () => void) => {
                    listeners.push(listener);
                    return { dispose: () => {} };
                },
            };

            const pending = executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project', cancellation, acquireToken: () => new Promise(() => undefined) });
            await new Promise(resolve => setImmediate(resolve));
            cancellation.isCancellationRequested = true;
            listeners.forEach(listener => listener());

            await expect(pending).rejects.toThrow('Cancelled by user');
            expect(https.request).not.toHaveBeenCalled();
        });

        test('refuses to send a request whose token cannot be obtained', async () => {
            mockPrepareRequest.mockReturnValue(prepared({ auth: PENDING_AUTH }));
            makeHttpsMock();

            await expect(executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project' }))
                .rejects.toThrow("Auth configuration 'login' (oauth2_authorization_code) requires a token that could not be obtained");
            expect(https.request).not.toHaveBeenCalled();
        });
    });

    describe('response mapping', () => {
        test('returns execution result with correct shape', async () => {
            mockPrepareRequest.mockReturnValue(prepared({ url: 'https://example.com/users' }));
            makeHttpsMock(201);

            const result = await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project' });

            expect(result.results).toHaveLength(1);
            expect(result.results[0]).toMatchObject({
                request_name: 'test-req',
                method: 'GET',
                url: 'https://example.com/users',
                status: 201,
            });
        });
    });

    describe('timeout', () => {
        test('triggers req.destroy with timeout error when request exceeds configured timeout', async () => {
            mockPrepareRequest.mockReturnValue(prepared({ timeout_ms: 10 }));

            let errorHandler: ((err: Error) => void) | undefined;
            const mockRequest = {
                on: jest.fn().mockImplementation((event: string, cb: (err: Error) => void) => {
                    if (event === 'error') errorHandler = cb;
                    return mockRequest;
                }),
                write: jest.fn(),
                end: jest.fn(),
                destroy: jest.fn().mockImplementation((err: Error) => { errorHandler?.(err); }),
            };
            (https.request as jest.Mock).mockReturnValue(mockRequest);

            await expect(executeRequest({
                requestName: 'test-req',
                sourceDirectory: '/tmp/project',
            })).rejects.toThrow('Request timed out after 10ms');

            expect(mockRequest.destroy).toHaveBeenCalledWith(
                expect.objectContaining({ message: 'Request timed out after 10ms' }),
            );
        });

        test('waits without a timer when the timeout exceeds what a timer can hold', async () => {
            mockPrepareRequest.mockReturnValue(prepared({ timeout_ms: 1e15 }));
            const setTimeoutSpy = jest.spyOn(global, 'setTimeout');
            makeHttpsMock();

            await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project' });

            expect(setTimeoutSpy).not.toHaveBeenCalledWith(expect.any(Function), 1e15);
            setTimeoutSpy.mockRestore();
        });

        test('cancels timeout timer on successful response so destroy is not called', async () => {
            mockPrepareRequest.mockReturnValue(prepared({ timeout_ms: 1000 }));

            const mockResponse = {
                statusCode: 200,
                headers: {},
                on: jest.fn().mockImplementation((event: string, cb: (...args: any[]) => void) => {
                    if (event === 'data') cb(Buffer.from('{}'));
                    if (event === 'end') cb();
                    return mockResponse;
                }),
            };
            const mockRequest = {
                on: jest.fn().mockReturnThis(),
                write: jest.fn().mockReturnThis(),
                end: jest.fn(),
                destroy: jest.fn(),
            };
            (https.request as jest.Mock).mockImplementation((_opts: any, cb: (res: any) => void) => {
                process.nextTick(() => cb(mockResponse));
                return mockRequest;
            });

            await executeRequest({ requestName: 'test-req', sourceDirectory: '/tmp/project' });

            expect(mockRequest.destroy).not.toHaveBeenCalled();
        });

        test('cancels timeout timer on request error so timeout does not fire additionally', async () => {
            mockPrepareRequest.mockReturnValue(prepared({ timeout_ms: 1000 }));

            let reqErrorHandler: ((err: Error) => void) | undefined;
            const mockRequest = {
                on: jest.fn().mockImplementation((event: string, cb: (err: Error) => void) => {
                    if (event === 'error') reqErrorHandler = cb;
                    return mockRequest;
                }),
                write: jest.fn(),
                end: jest.fn(),
                destroy: jest.fn(),
            };
            (https.request as jest.Mock).mockImplementation(() => {
                process.nextTick(() => reqErrorHandler?.(new Error('connection refused')));
                return mockRequest;
            });

            await expect(executeRequest({
                requestName: 'test-req',
                sourceDirectory: '/tmp/project',
            })).rejects.toThrow('connection refused');

            expect(mockRequest.destroy).not.toHaveBeenCalled();
        });
    });
});

describe('setDebugLogging', () => {
    it('toggles the library debug trace', async () => {
        await setDebugLogging(true);

        expect(mockSetDebugLogging).toHaveBeenCalledWith(true);
    });
});

describe('request details', () => {
    const editedDocument = { languageId: 'rq', isDirty: true, isUntitled: false, uri: { fsPath: '/tmp/project/main.rq' }, getText: () => '\n\nrq test_req("http://edited");' };

    beforeEach(() => {
        mockGetRequestDetails.mockReturnValue(JSON.stringify({ Request: 'test_req', Method: 'GET', URL: 'http://x', Headers: {}, file: '/tmp/project/main.rq', request_file: '/tmp/project/shared/b.rq', line: 2, character: 0 }));
        (vscode.workspace as any).textDocuments = [editedDocument];
    });

    afterEach(() => {
        (vscode.workspace as any).textDocuments = [];
    });

    test('shows the request from the saved file even when it has unsaved edits', async () => {
        await showRequest('test_req', '/tmp/project');

        expect(mockGetRequestDetails.mock.calls[0][0]).toBe('{}');
    });

    test('locates the request in the file that declares it', async () => {
        const target = await showRequest('test_req', '/tmp/project');

        expect([target.file, target.line, target.character]).toEqual(['/tmp/project/shared/b.rq', 2, 0]);
    });
});

describe('varRefs', () => {
    function makeDocument(uri: any, text: string, isUntitled = false) {
        return { uri, isUntitled, languageId: 'rq', isDirty: true, getText: () => text } as any;
    }

    afterEach(() => {
        (vscode.workspace as any).textDocuments = [];
    });

    test('resolves references against the unsaved text of the document', async () => {
        const doc = makeDocument({ fsPath: '/tmp/project/foo.rq' }, 'rq get(resource_id);');
        mockListVariableRefs.mockReturnValue('[]');

        await varRefs('resource_id', doc, new vscode.Position(0, 8), '/tmp/project');

        expect(JSON.parse(mockListVariableRefs.mock.calls[0][0])).toEqual({
            '/tmp/project/foo.rq': 'rq get(resource_id);',
        });
    });

    test('maps a reference back to the open document whatever the case of its drive letter', async () => {
        const doc = makeDocument({ fsPath: 'c:\\project\\foo.rq' }, 'rq get(base);');
        mockListVariableRefs.mockReturnValue(JSON.stringify([{ file: 'C:/project/foo.rq', line: 0, character: 7 }]));

        const target = await varRefs('base', doc, new vscode.Position(0, 8), 'c:/project');

        expect(target[0].uri).toBe(doc.uri);
    });

    test('leaves out unsaved documents of a sibling folder that shares the prefix', async () => {
        const doc = makeDocument({ fsPath: '/tmp/project/foo.rq' }, 'rq get(base);');
        const other = makeDocument({ fsPath: '/tmp/project-other/shared.rq' }, 'let base = "x";');
        (vscode.workspace as any).textDocuments = [doc, other];
        mockListVariableRefs.mockReturnValue('[]');

        await varRefs('base', doc, new vscode.Position(0, 8), '/tmp/project');

        expect(Object.keys(JSON.parse(mockListVariableRefs.mock.calls[0][0]))).toEqual(['/tmp/project/foo.rq']);
    });

    test('includes other unsaved documents of the folder', async () => {
        const doc = makeDocument({ fsPath: '/tmp/project/foo.rq' }, 'rq get(base);');
        const other = makeDocument({ fsPath: '/tmp/project/shared.rq' }, 'let base = "x";');
        (vscode.workspace as any).textDocuments = [doc, other];
        mockListVariableRefs.mockReturnValue('[]');

        await varRefs('base', doc, new vscode.Position(0, 8), '/tmp/project');

        expect(JSON.parse(mockListVariableRefs.mock.calls[0][0])).toEqual({
            '/tmp/project/foo.rq': 'rq get(base);',
            '/tmp/project/shared.rq': 'let base = "x";',
        });
    });

    test('passes the cursor position so a required variable stays in its request', async () => {
        const doc = makeDocument({ fsPath: '/tmp/project/foo.rq' }, 'rq get(resource_id);');
        mockListVariableRefs.mockReturnValue('[]');

        await varRefs('resource_id', doc, new vscode.Position(4, 12), '/tmp/project');

        const call = mockListVariableRefs.mock.calls[0];
        expect(call.slice(4)).toEqual(['/tmp/project/foo.rq', 4, 12]);
    });

    test('keeps the Windows drive letter as VS Code reports it', async () => {
        const doc = makeDocument({ fsPath: 'c:\\ws\\foo.rq' }, 'rq get(id);');
        mockListVariableRefs.mockReturnValue('[]');

        await varRefs('id', doc, new vscode.Position(0, 8), 'c:\\ws');

        expect(mockListVariableRefs.mock.calls[0][4]).toBe('c:/ws/foo.rq');
    });

    test('flags references that the endpoint shares with other requests', async () => {
        const uri = { fsPath: '/tmp/project/foo.rq' };
        const doc = makeDocument(uri, 'rq get(id);');
        mockListVariableRefs.mockReturnValue(JSON.stringify([
            { file: '/tmp/project/foo.rq', line: 0, character: 20, shared: true },
        ]));

        const target = await varRefs('id', doc, new vscode.Position(0, 8), '/tmp/project');

        expect(target).toEqual([{ uri, line: 0, character: 20, shared: true }]);
    });

    test('maps references in an untitled document back to that document', async () => {
        const uri = { fsPath: 'Untitled-1', path: 'Untitled-1', scheme: 'untitled' };
        const doc = makeDocument(uri, 'rq get(resource_id);', true);
        mockListVariableRefs.mockReturnValue(JSON.stringify([
            { file: '/tmp/project/Untitled-1', line: 0, character: 7 },
        ]));

        const target = await varRefs('resource_id', doc, new vscode.Position(0, 8), '/tmp/project');

        expect(target).toEqual([{ uri, line: 0, character: 7, shared: false }]);
    });
});

describe('requiredVariable', () => {
    function makeDocument(uri: any, text: string) {
        return { uri, isUntitled: false, languageId: 'rq', isDirty: true, getText: () => text } as any;
    }

    afterEach(() => {
        (vscode.workspace as any).textDocuments = [];
    });

    test('looks the variable up in the unsaved text at the cursor position', async () => {
        const doc = makeDocument({ fsPath: '/tmp/project/foo.rq' }, '[required(id)]\nrq get(id);');
        mockGetRequiredVariable.mockReturnValue('null');

        await requiredVariable('id', doc, new vscode.Position(1, 7), '/tmp/project');

        const call = mockGetRequiredVariable.mock.calls[0];
        expect(JSON.parse(call[0])).toEqual({ '/tmp/project/foo.rq': '[required(id)]\nrq get(id);' });
        expect(call.slice(1)).toEqual(['/tmp/project', 'id', '/tmp/project/foo.rq', 1, 7]);
    });

    test('returns the declaration rq reports', async () => {
        const doc = makeDocument({ fsPath: '/tmp/project/foo.rq' }, '[required(id)]\nrq get(id);');
        mockGetRequiredVariable.mockReturnValue(JSON.stringify({
            name: 'id', value: '', file: '/tmp/project/foo.rq', line: 0, character: 10, source: 'required',
        }));

        const target = await requiredVariable('id', doc, new vscode.Position(1, 7), '/tmp/project');

        expect(target).toMatchObject({ line: 0, character: 10, source: 'required' });
    });

    test('is undefined when no request at the position declares the variable', async () => {
        const doc = makeDocument({ fsPath: '/tmp/project/foo.rq' }, 'rq get(id);');
        mockGetRequiredVariable.mockReturnValue('null');

        const target = await requiredVariable('id', doc, new vscode.Position(0, 7), '/tmp/project');

        expect(target).toBeUndefined();
    });

    test('is undefined when the lookup fails', async () => {
        const doc = makeDocument({ fsPath: '/tmp/project/foo.rq' }, 'rq get(id);');
        mockGetRequiredVariable.mockImplementationOnce(() => { throw new Error('boom'); });

        const target = await requiredVariable('id', doc, new vscode.Position(0, 7), '/tmp/project');

        expect(target).toBeUndefined();
    });
});

describe('listEnvironmentsWithErrors', () => {
    test('returns the environment names and the files that failed to parse', async () => {
        mockListEnvironments.mockReturnValue(JSON.stringify({
            environments: [{ name: 'local', file: '/tmp/project/env.rq', line: 0, character: 0, color: null }],
            parse_errors: [{ severity: 'error', message: 'Unexpected end of file', line: 2, column: 0, file: '/tmp/project/broken.rq' }],
        }));

        const target = await listEnvironmentsWithErrors('/tmp/project');

        expect(target).toEqual({ environments: ['local'], colors: new Map(), errors: ['Unexpected end of file'] });
    });

    test('returns the ui color of the environments that declare one', async () => {
        mockListEnvironments.mockReturnValue(JSON.stringify({
            environments: [
                { name: 'local', file: '/tmp/project/env.rq', line: 0, character: 0, color: null },
                { name: 'production', file: '/tmp/project/env.rq', line: 5, character: 4, color: 'red' },
            ],
        }));

        const target = await listEnvironmentsWithErrors('/tmp/project');

        expect(target.colors).toEqual(new Map([['production', 'red']]));
    });
});

describe('listEnvironments', () => {
    test('returns only the environment names', async () => {
        mockListEnvironments.mockReturnValue(JSON.stringify({
            environments: [{ name: 'local', file: '/tmp/project/env.rq', line: 0, character: 0 }],
            parse_errors: [{ severity: 'error', message: 'Unexpected end of file', line: 2, column: 0, file: '/tmp/project/broken.rq' }],
        }));

        const target = await listEnvironments('/tmp/project');

        expect(target).toEqual(['local']);
    });
});

describe('listAuthConfigsWithErrors', () => {
    test('returns the auth configs and the files that failed to parse', async () => {
        mockListAuth.mockReturnValue(JSON.stringify({
            auth: [{ name: 'token', auth_type: 'bearer' }],
            parse_errors: [{ severity: 'error', message: 'Unexpected end of file', line: 2, column: 0, file: '/tmp/project/broken.rq' }],
        }));

        const target = await listAuthConfigsWithErrors('/tmp/project');

        expect(target).toEqual({ authConfigs: [{ name: 'token', auth_type: 'bearer' }], errors: ['Unexpected end of file'] });
    });
});

describe('authFields', () => {
    test('maps the fields of each auth type and asks rq-wasm only once', async () => {
        mockAuthFields.mockReturnValue(JSON.stringify([
            { auth_type: 'bearer', fields: [{ name: 'token', required: true }] },
        ]));

        const target = [await authFields(), await authFields()];

        expect([target, mockAuthFields.mock.calls.length]).toEqual([
            [{ bearer: [{ name: 'token', required: true }] }, { bearer: [{ name: 'token', required: true }] }],
            1,
        ]);
    });
});
