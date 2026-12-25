// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Wire;

namespace NxProto.Infrastructure.Generators.TypeScript;

/// <summary>
/// The part of packets.ts that does not depend on a packet: the packet header, and bounds-checked access to the buffer.
/// </summary>
internal static class TypeScriptRuntimeTemplate
{
    /// <param name="code">Where to write.</param>
    /// <param name="types">Types the packets use. Classes and functions for others are left out.</param>
    public static void Write(CodeBuilder code, IReadOnlyList<WireType> types)
    {
        bool Uses(OpaqueKind kind) => types.Any(t => t is WireType.Opaque opaque && opaque.Kind == kind);

        _ = code.AppendLine(Common);
        if (Uses(OpaqueKind.Guid))
        {
            _ = code.AppendLine(Guid);
        }
        if (Uses(OpaqueKind.DateTime) || Uses(OpaqueKind.DateTimeOffset))
        {
            _ = code.AppendLine(DateTime);
        }
        if (Uses(OpaqueKind.DateTime))
        {
            _ = code.AppendLine(DateTimeAccess);
        }
        if (Uses(OpaqueKind.DateTimeOffset))
        {
            _ = code.AppendLine(DateTimeOffset);
        }
    }

    private const string Guid = """
        /** A GUID travels as .NET holds it: the first three groups are little-endian. */
        function swapGuid(b: Uint8Array): Uint8Array {
          return new Uint8Array([b[3]!, b[2]!, b[1]!, b[0]!, b[5]!, b[4]!, b[7]!, b[6]!, ...b.subarray(8)]);
        }

        function writeGuid(w: WireWriter, value: string): void {
          if (!/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(value)) {
            throw new RangeError(`Not a GUID: ${value}`);
          }
          const digits = value.replace(/-/g, "");
          w.fixed(swapGuid(Uint8Array.from({ length: 16 }, (_, i) => parseInt(digits.slice(2 * i, 2 * i + 2), 16))), 16);
        }

        function readGuid(r: WireReader): string {
          const digits = Array.from(swapGuid(r.fixed(16)), (byte) => byte.toString(16).padStart(2, "0")).join("");
          return digits.replace(/^(.{8})(.{4})(.{4})(.{4})/, "$1-$2-$3-$4-");
        }

        """;

    private const string DateTime = """
        /**
         * A Date that keeps what .NET sends and a Date has no room for. Packets that were read hold these, so that sending
         * them on changes nothing. To write a moment, any Date will do.
         */
        export class DateTime extends Date {
          /** Steps of 100 ns since 0001-01-01. */
          public readonly ticks: bigint;
          /** The DateTimeKind: 0 when the sender did not say, 1 for UTC, 2 for the local time of the sender. */
          public readonly kind: number;

          /** The Date is right for UTC. Ticks of any other kind are taken as UTC, as nothing tells the difference. */
          constructor(ticks: bigint, kind: number = 1) {
            super(Number(ticks / 10000n) - 62135596800000);
            this.ticks = ticks;
            this.kind = kind;
          }

          /** Returns the same moment with ticks. */
          public static from(date: Date): DateTime {
            // Methods such as setHours change the Date and leave the ticks behind.
            if (date instanceof DateTime && date.getTime() === new DateTime(date.ticks).getTime()) {
              return date;
            }
            const ticks = (BigInt(date.getTime()) + 62135596800000n) * 10000n;
            if (ticks < 0n || ticks > 3155378975999999999n) {
              throw new RangeError("A date has to be in the years 1 to 9999");
            }
            return new DateTime(ticks);
          }
        }

        """;

    private const string DateTimeAccess = """
        function writeDateTime(w: WireWriter, value: Date): void {
          const { ticks, kind } = DateTime.from(value);
          w.uint64((BigInt(kind) << 62n) | ticks);
        }

        function readDateTime(r: WireReader): DateTime {
          const bits = r.uint64();
          return new DateTime(BigInt.asUintN(62, bits), Number(bits >> 62n));
        }

        """;

    private const string DateTimeOffset = """
        /** A moment together with the offset of the clock that showed it. */
        export class DateTimeOffset extends DateTime {
          /** Minutes that the clock is ahead of UTC. */
          public readonly offsetMinutes: number;

          constructor(utcTicks: bigint, offsetMinutes: number = 0) {
            super(utcTicks);
            this.offsetMinutes = offsetMinutes;
          }
        }

        function writeDateTimeOffset(w: WireWriter, value: Date): void {
          w.int64(DateTime.from(value).ticks);
          w.int16(value instanceof DateTimeOffset ? value.offsetMinutes : 0);
          w.skip(6);
        }

        function readDateTimeOffset(r: WireReader): DateTimeOffset {
          return r.skipAfter(new DateTimeOffset(r.int64(), r.int16()), 6);
        }

        """;

    private const string Common = """
        // <auto-generated/>
        // Generated by NxProto (TypeScript). DO NOT EDIT MANUALLY.

        /**
         * Header at the start of every packet.
         */
        export class PacketHeader {
          public static readonly SIZE: number = 6;

          public opcode: number;
          public flags: number;
          public priority: number;
          public sequenceId: number;

          constructor(opcode: number = 0, flags: number = 0, priority: number = 0, sequenceId: number = 0) {
            this.opcode = opcode & 0xffff;
            this.flags = flags & 0xff;
            this.priority = priority & 0xff;
            this.sequenceId = sequenceId & 0xffff;
          }

          public encode(dst: Uint8Array, offset: number = 0): void {
            const view = new DataView(dst.buffer, dst.byteOffset + offset, PacketHeader.SIZE);
            view.setUint16(0, this.opcode, true);
            view.setUint8(2, this.flags);
            view.setUint8(3, this.priority);
            view.setUint16(4, this.sequenceId, true);
          }

          public static decode(src: Uint8Array, offset: number = 0): PacketHeader {
            const view = new DataView(src.buffer, src.byteOffset + offset, PacketHeader.SIZE);
            return new PacketHeader(view.getUint16(0, true), view.getUint8(2), view.getUint8(3), view.getUint16(4, true));
          }
        }

        /** What a new packet can start with: any of its properties. */
        export type PacketInit<T> = Partial<Omit<T, "encode">>;

        const encoder = new TextEncoder();
        const decoder = new TextDecoder("utf-8", { ignoreBOM: true });

        /** Writes little-endian values into a buffer that grows. */
        class WireWriter {
          private buffer: Uint8Array;
          private view: DataView;
          private offset = 0;

          constructor(capacity: number) {
            this.buffer = new Uint8Array(capacity);
            this.view = new DataView(this.buffer.buffer);
          }

          public finish(): Uint8Array {
            return this.offset === this.buffer.byteLength ? this.buffer : this.buffer.slice(0, this.offset);
          }

          public bool(value: boolean): void { this.uint8(value ? 1 : 0); }
          public uint8(value: number): void { const at = this.claim(1); this.view.setUint8(at, value); }
          public int8(value: number): void { const at = this.claim(1); this.view.setInt8(at, value); }
          public uint16(value: number): void { const at = this.claim(2); this.view.setUint16(at, value, true); }
          public int16(value: number): void { const at = this.claim(2); this.view.setInt16(at, value, true); }
          public uint32(value: number): void { const at = this.claim(4); this.view.setUint32(at, value, true); }
          public int32(value: number): void { const at = this.claim(4); this.view.setInt32(at, value, true); }
          public uint64(value: bigint): void { const at = this.claim(8); this.view.setBigUint64(at, BigInt(value), true); }
          public int64(value: bigint): void { const at = this.claim(8); this.view.setBigInt64(at, BigInt(value), true); }
          public float32(value: number): void { const at = this.claim(4); this.view.setFloat32(at, value, true); }
          public float64(value: number): void { const at = this.claim(8); this.view.setFloat64(at, value, true); }

          public header(value: PacketHeader): void {
            this.uint16(value.opcode);
            this.uint8(value.flags);
            this.uint8(value.priority);
            this.uint16(value.sequenceId);
          }

          public fixed(value: Uint8Array, size: number): void {
            if (value.byteLength !== size) {
              throw new RangeError(`Expected ${size} bytes, got ${value.byteLength}`);
            }
            this.raw(value);
          }

          public binary(value: Uint8Array): void {
            this.int32(value.byteLength);
            this.raw(value);
          }

          public text(value: string): void {
            // Encodes in place. A unit of UTF-16 takes up to three bytes of UTF-8; what is not needed is given back.
            const text = `${value ?? ""}`; // plain JavaScript may pass a number, which has no length
            const at = this.claim(4 + 3 * text.length);
            const size = encoder.encodeInto(text, this.buffer.subarray(at + 4)).written!;
            this.view.setInt32(at, size, true);
            this.offset = at + 4 + size;
          }

          public sequence<T>(items: readonly T[], write: (item: T) => void): void {
            this.int32(items.length);
            items.forEach((item) => write(item));
          }

          public map<K, V>(entries: ReadonlyMap<K, V>, writeKey: (key: K) => void, writeValue: (value: V) => void): void {
            this.int32(entries.size);
            entries.forEach((value, key) => {
              writeKey(key);
              writeValue(value);
            });
          }

          public skip(size: number): void {
            const at = this.claim(size);
            this.buffer.fill(0, at, at + size);
          }

          public optional<T>(value: T | null, write: (value: T) => void): void {
            this.bool(value != null);
            if (value != null) {
              write(value);
            }
          }

          private raw(value: Uint8Array): void {
            const at = this.claim(value.byteLength);
            this.buffer.set(value, at);
          }

          /** Makes room and returns where it starts. Replaces buffer and view when full: call it before using them. */
          private claim(size: number): number {
            const at = this.offset;
            this.offset += size;
            if (this.offset > this.buffer.byteLength) {
              const grown = new Uint8Array(Math.max(this.offset, this.buffer.byteLength * 2));
              grown.set(this.buffer);
              this.buffer = grown;
              this.view = new DataView(grown.buffer);
            }
            return at;
          }
        }

        /** Reads little-endian values and throws when they are incomplete or malformed. */
        class WireReader {
          private readonly buffer: Uint8Array;
          private readonly view: DataView;
          private offset = 0;

          constructor(buffer: Uint8Array) {
            this.buffer = buffer;
            this.view = new DataView(buffer.buffer, buffer.byteOffset, buffer.byteLength);
          }

          /** Returns what was read, if that was everything. */
          public end<T>(packet: T): T {
            const left = this.buffer.byteLength - this.offset;
            if (left > 0) {
              throw new RangeError(`Malformed packet: ${left} bytes follow it`);
            }
            return packet;
          }

          public bool(): boolean { return this.uint8() !== 0; }
          public uint8(): number { return this.view.getUint8(this.claim(1)); }
          public int8(): number { return this.view.getInt8(this.claim(1)); }
          public uint16(): number { return this.view.getUint16(this.claim(2), true); }
          public int16(): number { return this.view.getInt16(this.claim(2), true); }
          public uint32(): number { return this.view.getUint32(this.claim(4), true); }
          public int32(): number { return this.view.getInt32(this.claim(4), true); }
          public uint64(): bigint { return this.view.getBigUint64(this.claim(8), true); }
          public int64(): bigint { return this.view.getBigInt64(this.claim(8), true); }
          public float32(): number { return this.view.getFloat32(this.claim(4), true); }
          public float64(): number { return this.view.getFloat64(this.claim(8), true); }

          public header(): PacketHeader {
            return new PacketHeader(this.uint16(), this.uint8(), this.uint8(), this.uint16());
          }

          public fixed(size: number): Uint8Array {
            const at = this.claim(size);
            return this.buffer.slice(at, at + size);
          }

          public binary(): Uint8Array {
            return this.fixed(this.length(1));
          }

          public text(): string {
            return decoder.decode(this.binary());
          }

          public sequence<T>(elementSize: number, read: () => T): T[] {
            const items: T[] = [];
            for (let left = this.length(elementSize); left > 0; left--) {
              items.push(read());
            }
            return items;
          }

          public map<K, V>(entrySize: number, readKey: () => K, readValue: () => V): Map<K, V> {
            return new Map(this.sequence(entrySize, () => [readKey(), readValue()] as const));
          }

          public skipAfter<T>(value: T, size: number): T {
            this.claim(size);
            return value;
          }

          public optional<T>(read: () => T): T | null {
            const flag = this.uint8();
            if (flag > 1) {
              throw new RangeError(`Malformed packet: ${flag} is not a null marker`);
            }
            return flag === 1 ? read() : null;
          }

          /** Reads a length that the rest of the buffer can hold. Null, sent as -1, reads as empty. */
          private length(elementSize: number): number {
            const length = this.int32();
            if (length < -1 || length * elementSize > this.buffer.byteLength - this.offset) {
              throw new RangeError(`Malformed packet: length ${length} at offset ${this.offset - 4}`);
            }
            return Math.max(length, 0);
          }

          private claim(size: number): number {
            const at = this.offset;
            if (size > this.buffer.byteLength - at) {
              throw new RangeError(`Buffer too small: ${size} bytes needed at offset ${at} of ${this.buffer.byteLength}`);
            }
            this.offset += size;
            return at;
          }
        }

        """;
}
