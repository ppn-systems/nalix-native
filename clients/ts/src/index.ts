// Public API. The folders mirror the .NET projects (Nalix.Abstractions, Nalix.Environment, Nalix.Codec, Nalix.SDK),
// and dependencies only point in this order: abstractions <- environment <- codec <- sdk.

export * from './abstractions/version.js';
export * from './abstractions/nalix-status.js';
export * from './abstractions/networking/packets/index.js';
export * from './abstractions/networking/protocols/index.js';
export * from './abstractions/security/cipher-suite-type.js';

export * from './environment/sequencing/sequence-counter.js';

export * from './codec/lz4/lz4-block-header.js';
export * from './codec/lz4/lz4-codec.js';
export * from './codec/protocol-frames/control.js';
export * from './codec/protocol-frames/directive.js';
export * from './codec/protocol-frames/security/proof-of-work.js';
export * from './codec/protocol-frames/session/session-resume.js';
export { POLY1305_TAG_SIZE, isSupportedCipherSuite } from './codec/security/aead/aead-suite.js';
export * from './codec/security/envelope-header.js';
export * from './codec/security/handshake-x25519.js';
export * from './codec/security/proof-of-work-solver.js';
export * from './codec/security/session-resume-proof.js';
export * from './codec/transforms/frame-cipher.js';
export * from './codec/transforms/frame-compression.js';
export * from './codec/transforms/frame-pipeline.js';

export * from './sdk/options/channel-config.js';
export * from './sdk/options/request-options.js';
export * from './sdk/options/request-outcome.js';
export * from './sdk/options/stream-options.js';
export * from './sdk/transport/connectivity-state.js';
export * from './sdk/transport/i-transport-session.js';
export * from './sdk/transport/session-state.js';
export * from './sdk/transport/transport-session.js';
export * from './sdk/transport/websocket-session.js';
export * from './sdk/transport/extensions/handshake-extensions.js';
export * from './sdk/transport/extensions/resume-extensions.js';
export type { PacketChannel } from './sdk/transport/extensions/channel-extensions.js';
export type { StreamItems } from './sdk/transport/extensions/stream-extensions.js';
export * from './sdk/transport/internal/pending-request-table.js';
export * from './sdk/transport/internal/reconnect-supervisor.js';
export * from './sdk/transport/internal/session-event-dispatcher.js';
export * from './sdk/transport/internal/ws/websocket-close.js';

// Ergonomic alias for familiar client naming
export { WebSocketSession as NalixClient } from './sdk/transport/websocket-session.js';
