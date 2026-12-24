// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Tests.Conformance.Drivers;
using Xunit;

namespace NxProto.Tests.Conformance;

public sealed class PythonConformanceTests : WireConformance
{
    [Fact]
    public async Task Codecs_AgreeWithNalix()
    {
        List<PacketType> types = await GenerateAsync("python");
        string driver = Path.Combine(Folder, "src", "driver.py");
        await File.WriteAllTextAsync(driver, PythonDriver.Create(SchemasOf(types)));

        await Task.WhenAll(
            RunAsync("python3", ["-W", "error", "-m", "unittest", "tests/test_packets.py"]),
            this.CheckPythonTypesAsync("src/packets.py", "tests/test_packets.py"),
            CheckAsync(types, hasNull: false, "python3", "-W", "error", driver));
    }

    [Fact]
    public async Task Values_KeepWhatDotNetHas()
    {
        _ = await GenerateAsync("python");
        await File.WriteAllTextAsync(Path.Combine(Folder, "src", "values.py"), """
            import copy
            import pickle
            from datetime import datetime, timedelta, timezone
            from decimal import Decimal

            from packets import (
                AllTypes, ByteInt64BooleanInt16Int32MemoryTuple, Collections, DateTime, Enumerations, Int32Int32Tuple, Large, Mood, PacketHeader,
                Rights, Signed, Tuples
            )


            def again(**members):
                return AllTypes.decode(AllTypes(**members).encode())


            def refused(action):
                try:
                    result = action()
                except ValueError:
                    return
                raise AssertionError(f"Accepted {result}")


            for text in ("-0.00", "1.10", "79228162514264337593543950335", "-7.9228162514264337593543950335", "0E-28"):
                assert str(again(money=Decimal(text)).money) == text
            for text, plain in (("1E+3", "1000"), ("0E-50", "0E-28"), ("5." + "0" * 40, "5." + "0" * 28)):
                assert str(again(money=Decimal(text)).money) == plain
            for text in ("NaN", "-Infinity", "79228162514264337593543950336", "1E+999999", "1E-29", "0." + "3" * 29):
                refused(lambda: AllTypes(money=Decimal(text)).encode())

            for ticks, kind in ((0, 0), (1, 3), (638000000000000007, 2), (3155378975999999999, 1)):
                moment = DateTime.from_ticks(ticks, kind)
                for same in (moment, again(when=moment).when, copy.deepcopy(moment), pickle.loads(pickle.dumps(moment))):
                    assert (same.ticks, same.kind) == (ticks, kind)
                    assert same == moment and not same != moment and hash(same) == hash(moment)
            assert DateTime.from_ticks(1) != DateTime.from_ticks(2) != "2"
            later = DateTime.from_ticks(638000000000000007, 0) + timedelta(days=1)
            assert (later.ticks, later.kind) == (638000864000000000, 1)
            clock = datetime(2024, 7, 1, 12, 0, 0, 5, timezone(timedelta(hours=-3, minutes=-30)))
            assert again(when=clock).when == clock
            assert str(again(when_there=clock).when_there) == str(clock)
            for wrong in (
                datetime(2024, 7, 1),
                datetime(1, 1, 1, tzinfo=timezone(timedelta(hours=1))),
                datetime(9999, 12, 31, 23, tzinfo=timezone(timedelta(hours=-1))),
            ):
                refused(lambda: AllTypes(when=wrong).encode())
                refused(lambda: AllTypes(when_there=wrong).encode())
            refused(lambda: AllTypes(when_there=datetime(1900, 1, 1, tzinfo=timezone(timedelta(seconds=30)))).encode())
            refused(lambda: DateTime.from_ticks(3155378976000000000))

            enums = Enumerations.decode(Enumerations(
                mood=Mood(5), rights=Rights(0x40000001), large=Large(12), map={Large(5): Signed(-5), Large.CLASS: None}).encode())
            assert isinstance(enums.mood, Mood) and enums.mood == 5 and enums.mood.name == "5"
            assert pickle.loads(pickle.dumps(enums.mood)) == copy.deepcopy(enums.mood) == 5
            assert enums.rights == 0x40000001 and Rights.READ in enums.rights
            assert enums.map == {5: -5, 2: None}
            assert Mood(127) is Mood.GOOD is Mood.FINE
            others = Enumerations.decode(Enumerations(rights=~Rights.READ).encode()).rights
            assert Rights.READ not in others and Rights.ADMIN | Rights.WRITE in others
            refused(lambda: Mood("GOOD"))

            assert Tuples.decode(Tuples(cells={Int32Int32Tuple(1, 2): "x"}).encode()).cells[Int32Int32Tuple(1, 2)] == "x"

            for name, value in dict(
                u8=256, i8=-129, u16=-1, i32=2**31, u64=2**64, i128=2**127, f32=1e39, f64=10**400, key=b"short", text="\ud800", shade=65536
            ).items():
                refused(lambda: AllTypes(**{name: value}).encode())
            refused(lambda: AllTypes(header=PacketHeader(65536)).encode())

            # Numbers that travel together, and lists of them, are refused like single ones.
            refused(lambda: Tuples(mixed=ByteInt64BooleanInt16Int32MemoryTuple(item1=256)).encode())
            refused(lambda: Collections(rows=[[1, 2**31]]).encode())
            data = Tuples().encode()
            refused(lambda: Tuples.decode(data[:9]))
            data = Collections(rows=[[1, 2, 3]]).encode()
            assert Collections.decode(data).rows == [[1, 2, 3]]
            at = data.index(bytes([3, 0, 0, 0, 1, 0, 0, 0, 2]))
            for count in (b"\xff\xff\xff\x7f", b"\xfe\xff\xff\xff"):
                refused(lambda: Collections.decode(data[:at] + count + data[at + 4:]))

            # A count that cannot be true is refused before anything is allocated for it.
            refused(lambda: Collections.decode(PacketHeader(Collections.OPCODE).encode() + b"\xff\xff\xff\x7f" + bytes(100)))
            """);
        _ = await RunAsync("python3", ["-W", "error", "src/values.py"]);
    }
}
