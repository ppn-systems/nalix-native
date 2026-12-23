// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Reflection.Metadata;

namespace NxProto.Infrastructure.Contracts;

/// <summary>
/// Understands the few instructions compilers use to return or store a constant integer.
/// </summary>
internal static class ConstantCode
{
    /// <summary>
    /// Returns the integer a method returns, or else the token of the static field whose value it returns. Both are empty when
    /// the method does anything else.
    /// </summary>
    public static (long? Value, int Field) Run(BlobReader code)
    {
        long? value = null;
        int field = 0;
        while (code.RemainingBytes > 0)
        {
            ILOpCode instruction = ReadInstruction(ref code);
            if (ReadInteger(instruction, ref code) is { } constant)
            {
                value = constant;
            }
            else if (instruction == ILOpCode.Ldsfld)
            {
                field = code.ReadInt32();
            }
            else if (instruction == ILOpCode.Ret)
            {
                return (value, field);
            }
            else if (instruction == ILOpCode.Br_s)
            {
                // Debug builds jump to the return at the end.
                _ = code.ReadSByte();
            }
            else if (instruction is not (ILOpCode.Nop or ILOpCode.Stloc_0 or ILOpCode.Ldloc_0 or ILOpCode.Conv_u2))
            {
                return default;
            }
        }
        return default;
    }

    /// <summary>Returns the integer a static constructor stores in a field, as long as it starts with simple assignments.</summary>
    public static long? FindStored(BlobReader code, int field)
    {
        long? value = null;
        while (code.RemainingBytes > 0)
        {
            ILOpCode instruction = ReadInstruction(ref code);
            if (ReadInteger(instruction, ref code) is { } constant)
            {
                value = constant;
            }
            else if (instruction == ILOpCode.Stsfld)
            {
                if (code.ReadInt32() == field)
                {
                    return value;
                }
                value = null;
            }
            else if (instruction is not (ILOpCode.Nop or ILOpCode.Conv_u2))
            {
                return null;
            }
        }
        return null;
    }

    private static ILOpCode ReadInstruction(ref BlobReader code)
    {
        byte first = code.ReadByte();
        return first == 0xFE ? (ILOpCode)(0xFE00 | code.ReadByte()) : (ILOpCode)first;
    }

    private static long? ReadInteger(ILOpCode instruction, ref BlobReader code) => instruction switch
    {
        >= ILOpCode.Ldc_i4_m1 and <= ILOpCode.Ldc_i4_8 => instruction - ILOpCode.Ldc_i4_0,
        ILOpCode.Ldc_i4_s => code.ReadSByte(),
        ILOpCode.Ldc_i4 => code.ReadInt32(),
        _ => null
    };
}
