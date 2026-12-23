// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Wire;

namespace NxProto.Infrastructure.Generators.Rust;

/// <summary>
/// The types of packets.rs that stand for values of .NET, each only where a packet uses it.
/// </summary>
internal static class RustValueTemplate
{
    private const string Guid = """
        /// A GUID. Prints and parses like `01234567-89ab-cdef-0123-456789abcdef`.
        #[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct Guid([u8; 16]);

        impl Guid {
            /// From the bytes in the order they are printed, which is also that of the crate `uuid`.
            pub const fn from_bytes(bytes: [u8; 16]) -> Self {
                Self(bytes)
            }

            /// The bytes in the order they are printed.
            pub const fn to_bytes(self) -> [u8; 16] {
                self.0
            }

            // .NET sends the first three groups in little-endian order.
            fn from_wire([a, b, c, d, e, f, g, h, rest @ ..]: [u8; 16]) -> Self {
                let [i, j, k, l, m, n, o, p] = rest;
                Self([d, c, b, a, f, e, h, g, i, j, k, l, m, n, o, p])
            }

            fn to_wire(self) -> [u8; 16] {
                Self::from_wire(self.0).0
            }
        }

        impl core::fmt::Display for Guid {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                for (i, byte) in self.0.iter().enumerate() {
                    if matches!(i, 4 | 6 | 8 | 10) {
                        f.write_str("-")?;
                    }
                    write!(f, "{byte:02x}")?;
                }
                Ok(())
            }
        }

        impl core::fmt::Debug for Guid {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                core::fmt::Display::fmt(self, f)
            }
        }

        /// A text is not a GUID.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct GuidParseError;

        impl core::fmt::Display for GuidParseError {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.write_str("the text is not a GUID")
            }
        }

        impl core::error::Error for GuidParseError {}

        impl core::str::FromStr for Guid {
            type Err = GuidParseError;

            fn from_str(text: &str) -> Result<Self, GuidParseError> {
                let text = text.as_bytes();
                if text.len() != 36 {
                    return Err(GuidParseError);
                }
                let mut value = 0u128;
                for (i, &letter) in text.iter().enumerate() {
                    if matches!(i, 8 | 13 | 18 | 23) {
                        if letter != b'-' {
                            return Err(GuidParseError);
                        }
                        continue;
                    }
                    let digit = char::from(letter).to_digit(16).ok_or(GuidParseError)?;
                    value = value << 4 | u128::from(digit);
                }
                Ok(Self(value.to_be_bytes()))
            }
        }

        """;

    private const string DateTime = """
        /// A moment as .NET counts it: in steps of 100 ns, with a mark that tells whether it is in UTC. Prints like
        /// `2026-07-01T09:30:00.0000000Z`. Converts from and to `SystemTime`, except on targets without an operating system.
        #[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
        pub struct DateTime(u64);

        impl DateTime {
            const TICKS: u64 = (1 << 62) - 1;
            const MAX_TICKS: i128 = 3_155_378_975_999_999_999;
            const UNIX_EPOCH_TICKS: i128 = 621_355_968_000_000_000;

            /// From steps of 100 ns since 0001-01-01 in UTC.
            pub const fn from_ticks(ticks: u64) -> Self {
                Self(ticks & Self::TICKS | 1 << 62)
            }

            /// Steps of 100 ns since 0001-01-01.
            pub const fn ticks(self) -> u64 {
                self.0 & Self::TICKS
            }

            /// The DateTimeKind: 0 when the sender did not say, 1 for UTC, 2 for the local time of the sender.
            pub const fn kind(self) -> u8 {
                (self.0 >> 62) as u8
            }

            /// From milliseconds since 1970 in UTC. Limited to the years 1 to 9999.
            pub fn from_unix_millis(millis: i64) -> Self {
                Self::from_unix_ticks(i128::from(millis) * 10_000)
            }

            /// Milliseconds since 1970, negative before it.
            pub fn unix_millis(self) -> i64 {
                ((i128::from(self.ticks()) - Self::UNIX_EPOCH_TICKS).div_euclid(10_000)) as i64
            }

            fn from_unix_ticks(ticks: i128) -> Self {
                Self::from_ticks((ticks + Self::UNIX_EPOCH_TICKS).clamp(0, Self::MAX_TICKS) as u64)
            }

            fn from_wire(bytes: [u8; 8]) -> Self {
                Self(u64::from_le_bytes(bytes))
            }

            fn to_wire(self) -> [u8; 8] {
                self.0.to_le_bytes()
            }
        }

        impl core::fmt::Display for DateTime {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                let seconds = self.ticks() / 10_000_000;
                // Years that begin in March have their leap day at the end; 400 of them have 146097 days.
                let days = seconds / 86_400 + 306;
                let day = days % 146_097;
                let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
                let day = day - (365 * year + year / 4 - year / 100);
                let month = (5 * day + 2) / 153;
                let day = day - (153 * month + 2) / 5 + 1;
                let (month, next) = if month < 10 { (month + 3, 0) } else { (month - 9, 1) };
                let year = year + days / 146_097 * 400 + next;
                let (hour, minute, second) = (seconds / 3_600 % 24, seconds / 60 % 60, seconds % 60);
                let fraction = self.ticks() % 10_000_000;
                write!(f, "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{fraction:07}")?;
                f.write_str(if self.kind() == 1 { "Z" } else { "" })
            }
        }

        impl core::fmt::Debug for DateTime {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                core::fmt::Display::fmt(self, f)
            }
        }

        #[cfg(not(target_os = "none"))]
        mod system_time {
            extern crate std;

            use super::DateTime;
            use core::time::Duration;
            use std::time::{SystemTime, UNIX_EPOCH};

            impl DateTime {
                /// This moment in UTC.
                pub fn now() -> Self {
                    SystemTime::now().into()
                }

                /// The moment as the system counts it. None when the system cannot count that far back.
                pub fn system_time(self) -> Option<SystemTime> {
                    let ticks = i128::from(self.ticks()) - Self::UNIX_EPOCH_TICKS;
                    let distance = ticks.unsigned_abs() as u64;
                    let distance = Duration::new(distance / 10_000_000, (distance % 10_000_000) as u32 * 100);
                    if ticks < 0 { UNIX_EPOCH.checked_sub(distance) } else { UNIX_EPOCH.checked_add(distance) }
                }
            }

            /// Leaves out what is shorter than 100 ns. Limited to the years 1 to 9999.
            impl From<SystemTime> for DateTime {
                fn from(time: SystemTime) -> Self {
                    let nanos = match time.duration_since(UNIX_EPOCH) {
                        Ok(after) => after.as_nanos() as i128,
                        Err(before) => -(before.duration().as_nanos() as i128),
                    };
                    Self::from_unix_ticks(nanos.div_euclid(100))
                }
            }
        }

        """;

    private const string DateTimeOffset = """
        /// A moment together with the offset of the clock that showed it.
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
        pub struct DateTimeOffset {
            /// The moment in UTC.
            pub date_time: DateTime,
            /// Minutes that the clock is ahead of UTC.
            pub offset_minutes: i16,
        }

        impl DateTimeOffset {
            fn from_wire(bytes: [u8; 16]) -> Self {
                let [a, b, c, d, e, f, g, h, i, j, ..] = bytes;
                Self {
                    date_time: DateTime::from_ticks(u64::from_le_bytes([a, b, c, d, e, f, g, h])),
                    offset_minutes: i16::from_le_bytes([i, j]),
                }
            }

            fn to_wire(self) -> [u8; 16] {
                (u128::from(self.date_time.ticks()) | u128::from(self.offset_minutes as u16) << 64).to_le_bytes()
            }
        }

        impl From<DateTime> for DateTimeOffset {
            fn from(date_time: DateTime) -> Self {
                Self { date_time, offset_minutes: 0 }
            }
        }

        """;

    public static void Write(CodeBuilder code, IReadOnlyList<WireType> types)
    {
        bool Uses(OpaqueKind kind) => types.Any(t => t is WireType.Opaque opaque && opaque.Kind == kind);

        if (Uses(OpaqueKind.Guid))
        {
            _ = code.AppendLine(Guid);
        }
        if (Uses(OpaqueKind.DateTime) || Uses(OpaqueKind.DateTimeOffset))
        {
            _ = code.AppendLine(DateTime);
        }
        if (Uses(OpaqueKind.DateTimeOffset))
        {
            _ = code.AppendLine(DateTimeOffset);
        }
    }
}
