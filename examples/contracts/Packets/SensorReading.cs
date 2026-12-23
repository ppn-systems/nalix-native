// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Serialization;
using Nalix.Codec.DataFrames;

namespace Chat.Contracts.Packets;

/// <summary>A packet of fixed size, as a microcontroller would send it.</summary>
[Packet]
[GenerateFormatter]
[SerializePackable(SerializeLayout.Explicit)]
public sealed partial class SensorReading : PacketBase<SensorReading>, IPacketStaticOpcode
{
    /// <inheritdoc/>
    public static ushort StaticOpCode => 0x1006;

    /// <summary>Identifies the device.</summary>
    [SerializeOrder(0)]
    public uint DeviceId { get; set; }

    /// <summary>Degrees Celsius.</summary>
    [SerializeOrder(1)]
    public float Temperature { get; set; }

    /// <summary>Voltage of the battery.</summary>
    [SerializeOrder(2)]
    public ushort BatteryMillivolts { get; set; }
}
