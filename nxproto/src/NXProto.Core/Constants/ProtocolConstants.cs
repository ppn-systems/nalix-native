// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NXProto.Core.Constants;

/// <summary>
/// Constants of the Nalix wire format.
/// </summary>
public static class ProtocolConstants
{
    /// <summary>
    /// Size of the packet header: OpCode (2) + Flags (1) + Priority (1) + SequenceId (2).
    /// </summary>
    public const int PacketHeaderSize = 6;
}
