// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Wire;

namespace NxProto.Infrastructure.Generators.C;

/// <summary>
/// The functions of packets.c that turn values of .NET into what C programs work with, each only where a packet needs it.
/// </summary>
internal static class CValueTemplate
{
    private const string Text = """
        Text text_of(const char* value)
        {
            size_t length = value ? strlen(value) : 0;
            Text text = { length > INT32_MAX ? INT32_MAX : (int32_t)length, NULL };
            memcpy(&text.data, &value, sizeof(value)); // the only way past const without a warning
            return text;
        }

        """;

    private const string Guid = """
        // The place of each printed byte: .NET holds the first three groups in little-endian order.
        static const uint8_t nx_guid_order[16] = { 3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15 };

        static bool nx_is_guid_dash(size_t byte)
        {
            return byte == 4 || byte == 6 || byte == 8 || byte == 10;
        }

        bool guid_parse(const char* text, Guid* value)
        {
            Guid parsed = { { 0 } };
            if (!text || !value) return false;
            for (size_t i = 0; i < 16; i++) {
                unsigned byte = 0;
                if (nx_is_guid_dash(i) && *text++ != '-') return false;
                for (int digit = 0; digit < 2; digit++) {
                    char c = *text;
                    if (c >= '0' && c <= '9') byte = byte << 4 | (unsigned)(c - '0');
                    else if (c >= 'a' && c <= 'f') byte = byte << 4 | (unsigned)(c - 'a' + 10);
                    else if (c >= 'A' && c <= 'F') byte = byte << 4 | (unsigned)(c - 'A' + 10);
                    else return false;
                    text++;
                }
                parsed.data[nx_guid_order[i]] = (uint8_t)byte;
            }
            if (*text) return false;
            *value = parsed;
            return true;
        }

        void guid_format(Guid value, char text[37])
        {
            for (size_t i = 0; i < 16; i++) {
                uint8_t byte = value.data[nx_guid_order[i]];
                if (nx_is_guid_dash(i)) *text++ = '-';
                *text++ = "0123456789abcdef"[byte >> 4];
                *text++ = "0123456789abcdef"[byte & 15];
            }
            *text = 0;
        }

        """;

    private const string DateTime = """
        DateTime date_time_from_unix_ms(int64_t milliseconds)
        {
            const int64_t epoch = 62135596800000, last = 253402300799999; // the years 1 to 9999
            if (milliseconds < -epoch) milliseconds = -epoch;
            if (milliseconds > last) milliseconds = last;
            return (milliseconds + epoch) * 10000 | (int64_t)1 << 62;
        }

        int64_t date_time_to_unix_ms(DateTime value)
        {
            return (int64_t)(((uint64_t)value & (UINT64_MAX >> 2)) / 10000) - 62135596800000;
        }

        """;

    public static void Write(CodeBuilder code, IReadOnlyList<WireType> types)
    {
        if (types.Any(t => t is WireType.Text))
        {
            _ = code.AppendLine(Text);
        }
        if (types.Any(t => t is WireType.Opaque { Kind: OpaqueKind.Guid }))
        {
            _ = code.AppendLine(Guid);
        }
        if (CTypeMapper.UsesDateTime(types))
        {
            _ = code.AppendLine(DateTime);
        }
    }
}
