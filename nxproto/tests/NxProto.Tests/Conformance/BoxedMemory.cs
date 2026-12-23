// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace NxProto.Tests.Conformance;

/// <summary>
/// Gives access to the bytes of a struct of any type.
/// </summary>
internal static class BoxedMemory
{
    /// <summary>Returns the memory of a boxed struct without references.</summary>
    public static Span<byte> Of(object value)
        => MemoryMarshal.CreateSpan(ref Unsafe.As<Box>(value).First, RuntimeHelpers.SizeOf(value.GetType().TypeHandle));

    private sealed class Box
    {
        public byte First;
    }
}
