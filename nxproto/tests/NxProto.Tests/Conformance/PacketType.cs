// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Diagnostics.CodeAnalysis;
using System.Reflection;
using NxProto.Domain.Schemas;

namespace NxProto.Tests.Conformance;

/// <summary>
/// A packet class of the test contracts together with the schema NxProto read for it.
/// </summary>
internal sealed class PacketType(Type type, PacketSchema schema)
{
    private delegate object? Deserializer(ReadOnlySpan<byte> data);

    private readonly MethodInfo _serialize = type.GetMethod("Serialize", BindingFlags.Public | BindingFlags.Instance, [])!;

    private readonly Deserializer _deserialize =
        type.GetMethod("Deserialize", BindingFlags.Public | BindingFlags.Static | BindingFlags.FlattenHierarchy, [typeof(ReadOnlySpan<byte>)])!
            .CreateDelegate<Deserializer>();

    public PacketSchema Schema => schema;

    /// <summary>Returns a packet with random content.</summary>
    public object Create(RandomValues random)
    {
        object packet = Activator.CreateInstance(type)!;
        random.Fill(packet, schema.Fields);
        return packet;
    }

    /// <summary>Returns the bytes Nalix writes for a packet.</summary>
    public byte[] Serialize(object packet) => (byte[])_serialize.Invoke(packet, null)!;

    /// <summary>Whether Nalix can read <paramref name="data"/>.</summary>
    [SuppressMessage("Design", "CA1031", Justification = "Damaged packets make Nalix throw all kinds of exceptions.")]
    public bool TryDeserialize(byte[] data, [NotNullWhen(true)] out object? packet)
    {
        try
        {
            packet = _deserialize(data);
            return packet is not null;
        }
        catch (Exception)
        {
            packet = null;
            return false;
        }
    }
}
