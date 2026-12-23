// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace Chat.Contracts.Packets;

/// <summary>How an attempt to sign in ended.</summary>
public enum LoginStatus : byte
{
    /// <summary>The user is signed in now.</summary>
    Accepted = 0,

    /// <summary>There is no such user, or the password is another one.</summary>
    WrongPassword = 1,

    /// <summary>The user may not sign in any more.</summary>
    Banned = 2
}
