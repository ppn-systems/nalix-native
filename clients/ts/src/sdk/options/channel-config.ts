import { CipherSuiteType } from '../../abstractions/security/cipher-suite-type.js';

/**
 * Configuration options for establishing a Nalix WebSocket channel.
 */
export interface ChannelConfigOptions {
  url?: string;
  host?: string;
  port?: number;
  path?: string;
  useTls?: boolean;
  subprotocol?: string;
  /** How long opening the connection and the handshake may each take. Default 10000; 0 sets no limit. */
  connectTimeoutMs?: number;
  /** How long an attempt of a request waits for its reply. Default 5000; 0 sets no limit. */
  requestTimeoutMs?: number;
  /** Largest frame that is sent or accepted, in bytes. Default 1048576 (1 MiB), as in the host. */
  maxMessageSize?: number;
  /** Reopen a connection that was lost. Default false. */
  autoReconnect?: boolean;
  /** Wait before the first reconnect attempt; doubles for each further one, with +/-20% jitter. Default 500. */
  reconnectIntervalMs?: number;
  /** Reconnect attempts in a row before giving up, which `onError` reports. Default 0: no limit. */
  maxReconnectAttempts?: number;
  heartbeatIntervalMs?: number;
  compressionEnabled?: boolean;
  compressionThreshold?: number;
  algorithm?: CipherSuiteType;
  serverPublicKey?: Uint8Array;
  allowTofu?: boolean;
  resumeEnabled?: boolean;
  resumeTimeoutMs?: number;
  resumeFallbackToHandshake?: boolean;
  /**
   * When auto-reconnect reopens the transport of a session that was authenticated, run connectWithResume()
   * (resume, or a full handshake as fallback) before the session counts as recovered. Default true.
   */
  resumeOnReconnect?: boolean;
  /** Longest wait between two reconnect attempts. Default 30000. */
  maxReconnectDelayMs?: number;
  /** How long one keep-alive ping waits for its PONG, at least 100. Default 5000. */
  heartbeatTimeoutMs?: number;
  /** Consecutive missed PONGs after which the connection counts as dead. Default 3. */
  heartbeatMissThreshold?: number;
  /**
   * Called with a server static key that was trusted on first use, once its handshake succeeded. Store the key and
   * pass it as `serverPublicKey` next time to keep the trust across page loads. Errors it throws are ignored.
   */
  onServerKeyTrusted?: (serverPublicKey: Uint8Array) => void;
}

/** Default of every option that has one. The single place defaults are defined. */
const DEFAULTS = {
  connectTimeoutMs: 10000,
  requestTimeoutMs: 5000,
  maxMessageSize: 1024 * 1024,
  autoReconnect: false,
  reconnectIntervalMs: 500,
  maxReconnectDelayMs: 30000,
  maxReconnectAttempts: 0,
  heartbeatIntervalMs: 0,
  heartbeatTimeoutMs: 5000,
  heartbeatMissThreshold: 3,
  compressionEnabled: true,
  compressionThreshold: 512,
  algorithm: CipherSuiteType.Chacha20Poly1305,
  allowTofu: true,
  resumeEnabled: true,
  resumeTimeoutMs: 3000,
  resumeFallbackToHandshake: true,
  resumeOnReconnect: true,
} as const;

const DEFAULT_PATH = '/ws/';

interface Endpoint {
  host: string;
  port: number;
  path: string;
  useTls: boolean;
}

const defaultPort = (useTls: boolean): number => (useTls ? 443 : 80);

/** Works out the endpoint of `options`; explicit host/port/path/useTls win over the parts of `url`. */
function resolveEndpoint(options: ChannelConfigOptions, fallbackHost: string): Endpoint {
  let parsed: URL | null = null;
  if (options.url) {
    try {
      parsed = new URL(options.url);
    } catch {
      // Not an absolute URL: fall back to the defaults below.
    }
  }

  const useTls = options.useTls ?? (parsed ? parsed.protocol === 'wss:' || parsed.protocol === 'https:' : true);
  const port = options.port ?? (parsed?.port ? parseInt(parsed.port, 10) : defaultPort(useTls));
  const path = options.path || parsed?.pathname || DEFAULT_PATH;
  return {
    host: options.host ?? parsed?.hostname ?? fallbackHost,
    port,
    path: path.startsWith('/') ? path : `/${path}`,
    useTls,
  };
}

/** Immutable configuration of one session. */
export class ChannelConfig {
  public readonly host: string;
  public readonly port: number;
  public readonly path: string;
  public readonly useTls: boolean;
  public readonly subprotocol?: string;
  public readonly connectTimeoutMs: number;
  public readonly requestTimeoutMs: number;
  public readonly maxMessageSize: number;
  public readonly autoReconnect: boolean;
  public readonly reconnectIntervalMs: number;
  public readonly maxReconnectDelayMs: number;
  public readonly maxReconnectAttempts: number;
  public readonly heartbeatIntervalMs: number;
  public readonly heartbeatTimeoutMs: number;
  public readonly heartbeatMissThreshold: number;
  public readonly compressionEnabled: boolean;
  public readonly compressionThreshold: number;
  public readonly algorithm: CipherSuiteType;
  public readonly serverPublicKey?: Uint8Array;
  public readonly allowTofu: boolean;
  public readonly onServerKeyTrusted?: (serverPublicKey: Uint8Array) => void;
  public readonly resumeEnabled: boolean;
  public readonly resumeTimeoutMs: number;
  public readonly resumeFallbackToHandshake: boolean;
  public readonly resumeOnReconnect: boolean;
  private readonly _overrideUrl?: string;

  constructor(source: ChannelConfigOptions | string) {
    const options: ChannelConfigOptions = typeof source === 'string' ? { url: source } : source;
    // A bare string that is not a URL is taken as a host name.
    const endpoint = resolveEndpoint(options, typeof source === 'string' ? source : 'localhost');

    this._overrideUrl = options.url || undefined;
    this.host = endpoint.host;
    this.port = endpoint.port;
    this.path = endpoint.path;
    this.useTls = endpoint.useTls;

    this.subprotocol = options.subprotocol;
    this.serverPublicKey = options.serverPublicKey;
    this.onServerKeyTrusted = options.onServerKeyTrusted;

    this.connectTimeoutMs = options.connectTimeoutMs ?? DEFAULTS.connectTimeoutMs;
    this.requestTimeoutMs = options.requestTimeoutMs ?? DEFAULTS.requestTimeoutMs;
    this.maxMessageSize = options.maxMessageSize ?? DEFAULTS.maxMessageSize;
    this.autoReconnect = options.autoReconnect ?? DEFAULTS.autoReconnect;
    this.reconnectIntervalMs = options.reconnectIntervalMs ?? DEFAULTS.reconnectIntervalMs;
    this.maxReconnectDelayMs = options.maxReconnectDelayMs ?? DEFAULTS.maxReconnectDelayMs;
    this.maxReconnectAttempts = options.maxReconnectAttempts ?? DEFAULTS.maxReconnectAttempts;
    this.heartbeatIntervalMs = options.heartbeatIntervalMs ?? DEFAULTS.heartbeatIntervalMs;
    this.heartbeatTimeoutMs = options.heartbeatTimeoutMs ?? DEFAULTS.heartbeatTimeoutMs;
    this.heartbeatMissThreshold = options.heartbeatMissThreshold ?? DEFAULTS.heartbeatMissThreshold;
    this.compressionEnabled = options.compressionEnabled ?? DEFAULTS.compressionEnabled;
    this.compressionThreshold = options.compressionThreshold ?? DEFAULTS.compressionThreshold;
    this.algorithm = options.algorithm ?? DEFAULTS.algorithm;
    this.allowTofu = options.allowTofu ?? DEFAULTS.allowTofu;
    this.resumeEnabled = options.resumeEnabled ?? DEFAULTS.resumeEnabled;
    this.resumeTimeoutMs = options.resumeTimeoutMs ?? DEFAULTS.resumeTimeoutMs;
    this.resumeFallbackToHandshake = options.resumeFallbackToHandshake ?? DEFAULTS.resumeFallbackToHandshake;
    this.resumeOnReconnect = options.resumeOnReconnect ?? DEFAULTS.resumeOnReconnect;
  }

  public get url(): string {
    if (this._overrideUrl) {
      return this._overrideUrl;
    }
    const scheme = this.useTls ? 'wss' : 'ws';
    const hostPort = this.port === defaultPort(this.useTls) ? this.host : `${this.host}:${this.port}`;
    return `${scheme}://${hostPort}${this.path}`;
  }
}
