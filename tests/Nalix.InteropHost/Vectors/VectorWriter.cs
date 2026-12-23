// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Buffers.Binary;
using System.Diagnostics.CodeAnalysis;
using System.Globalization;
using Nalix.Abstractions;
using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Primitives;
using Nalix.Abstractions.Security;
using Nalix.Codec.LZ4;

using Nalix.Codec.Security;
using Nalix.Codec.Security.Asymmetric;
using Nalix.Codec.Security.Hashing;
using Nalix.Codec.Transforms;
using Nalix.Environment.Memory;

namespace Nalix.InteropHost.Vectors;

/// <summary>
/// Writes down what Nalix makes of many inputs, so that the clients can be compared with it without a host. The format is
/// described in tests/README.md.
/// </summary>
[SuppressMessage("Security", "CA5394", Justification = "Test data has to be repeatable, not secret.")]
internal sealed class VectorWriter
{
    private const string Refused = "refused";

    private readonly Random _random = new(20260701);

    /// <summary>Writes all files to a folder.</summary>
    public void Write(string directory)
    {
        File.WriteAllLines(Path.Combine(directory, "lz4.txt"), this.Compressed());
        File.WriteAllLines(Path.Combine(directory, "cipher.txt"), this.Encrypted());
        File.WriteAllLines(Path.Combine(directory, "keys.txt"), this.Keys());
    }

    private IEnumerable<string> Compressed()
    {
        // Around the limits of LZ4: the last 5 and 12 bytes, lengths of 15 and 255 more, offsets of 64 KB.
        int[] sizes = [1, 4, 5, 6, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 33, 64, 100, 269, 270, 271, 272, 273, 274, 275, 524, 525, 526, 529, 530, 1000];
        foreach (int size in sizes)
        {
            yield return Good(new Payload([0x5A], size));
            yield return Good(new Payload(this.Bytes(3), 1 + (size / 3)));
            yield return Good(new Payload(this.Words(size), 1));
            yield return Good(new Payload(this.Bytes(size), 1));
            yield return Good(new Payload(this.Bytes(size), 1), new Payload([1], size), new Payload(this.Bytes(size), 1));
        }

        byte[] block = this.Bytes(300);
        foreach (int distance in (int[])[65_000, 65_234, 65_235, 65_236, 65_237, 65_535, 65_536, 65_537, 70_000])
        {
            yield return Good(new Payload(block, 1), new Payload([0], distance), new Payload(block, 1));
        }
        yield return Good(new Payload([0], 256 * 1024));
        yield return Good(new Payload(this.Words(20_000), 13));

        // Damaged copies of a short frame: what one of both accepts, the other has to accept with the same result.
        byte[] payload = [.. this.Words(60), .. new byte[40], .. this.Bytes(20), .. this.Words(40)];
        byte[] frame = Compress(payload);
        for (int i = 0; i < 1500; i++)
        {
            byte[] damaged = this.Damage(frame, from: i % 3 == 0 ? 0 : LZ4BlockHeader.Size);
            yield return $"damaged {Hex(damaged)} {(TryDecompress(damaged) is { } result ? Hex(result) : Refused)}";
        }
    }

    private static string Good(params Payload[] parts)
    {
        byte[] payload = [.. parts.SelectMany(p => p.ToArray())];
        return $"good {string.Join('+', (object[])parts)} {Hex(Compress(payload))}";
    }

    private static byte[] Compress(byte[] payload)
    {
        byte[] output = new byte[LZ4BlockEncoder.GetMaxLength(payload.Length)];
        return output.AsSpan(0, LZ4Codec.Encode(payload, output)).ToArray();
    }

    private static byte[]? TryDecompress(byte[] frame)
    {
        // As a packet, because that is where the limits for sizes are checked.
        byte[] packet = [.. Header(PacketFlags.COMPRESSED), .. frame];
        using BufferLease source = BufferLease.CopyFrom(packet);
        if (!FrameCompression.TryDecompressFrame(source.AsRef(), out IBufferLease? result))
        {
            return null;
        }
        using (result)
        {
            return result.Span[PacketHeader.Size..].ToArray();
        }
    }

    private IEnumerable<string> Encrypted()
    {
        CipherSuiteType[] suites = [CipherSuiteType.Chacha20Poly1305, CipherSuiteType.Salsa20Poly1305];
        foreach (CipherSuiteType suite in suites)
        {
            // Around the blocks of the ciphers (64) and of Poly1305 (16).
            foreach (int size in (int[])[1, 15, 16, 17, 31, 32, 33, 63, 64, 65, 127, 128, 129, 255, 256, 257, 1000, 5000])
            {
                byte[] key = this.Bytes(32);
                uint sequence = size switch { 1 => 1, 15 => uint.MaxValue, _ => (uint)this._random.NextInt64(uint.MaxValue) };
                byte[] packet = [.. Header((PacketFlags)(_random.Next(256) & ~(int)(PacketFlags.ENCRYPTED | PacketFlags.COMPRESSED))), .. this.Bytes(size)];
                yield return string.Create(
                    CultureInfo.InvariantCulture, $"good {Hex(key)} {(int)suite} {sequence} {Hex(packet)} {Hex(Encrypt(packet, key, sequence, suite))}");
            }

            byte[] shared = this.Bytes(32);
            byte[] whole = Encrypt([.. Header(PacketFlags.NONE), .. this.Bytes(20)], shared, 7, suite);
            for (int i = 0; i < whole.Length; i++)
            {
                // Without the flag it would be a plain packet.
                byte[] damaged = [.. whole];
                damaged[i] ^= (byte)(1 << _random.Next(8));
                damaged[2] |= (byte)PacketFlags.ENCRYPTED;
                if (!damaged.AsSpan().SequenceEqual(whole))
                {
                    yield return $"damaged {Hex(shared)} {Hex(damaged)} {TryDecrypt(damaged, shared, suite)}";
                }
                yield return $"damaged {Hex(shared)} {Hex(whole.AsSpan(0, i))} {TryDecrypt(whole[..i], shared, suite)}";
            }
        }
    }

    private static byte[] Encrypt(byte[] packet, byte[] key, uint sequence, CipherSuiteType suite)
    {
        using BufferLease source = BufferLease.CopyFrom(packet);
        using IBufferLease result = FrameCipher.EncryptFrame(source.AsRef(), key, sequence, suite);
        return result.Span.ToArray();
    }

    private static string TryDecrypt(byte[] frame, byte[] key, CipherSuiteType suite)
    {
        using BufferLease source = BufferLease.CopyFrom(frame);
        if (!FrameCipher.TryDecryptFrame(source.AsRef(), key, suite, out uint _, out IBufferLease? result))
        {
            return Refused;
        }
        using (result)
        {
            return Hex(result.Span);
        }
    }

    private IEnumerable<string> Keys()
    {
        for (int i = 0; i < 10; i++)
        {
            Bytes32 a = new(this.Bytes(32));
            Bytes32 b = new(this.Bytes(32));
            Bytes32 c = new(this.Bytes(32));
            Bytes32 d = new(this.Bytes(32));
            string input = $"{Hex(a)} {Hex(b)}";
            yield return $"master {input} {Hex(HandshakeX25519.ComputeMasterSecret(a, b))}";
            yield return $"server-proof {input} {Hex(HandshakeX25519.ComputeServerProof(a, b))}";
            yield return $"client-proof {input} {Hex(HandshakeX25519.ComputeClientProof(a, b))}";
            yield return $"server-finish {input} {Hex(HandshakeX25519.ComputeServerFinishProof(a, b))}";
            yield return $"rekey {Hex(a)} {Hex(HandshakeX25519.DeriveRekeySecret(a))}";
            yield return $"transcript {input} {Hex(c)} {Hex(d)} {Hex(HandshakeX25519.ComputeTranscriptHash(a, b, c, d))}";
            yield return $"session {input} {Hex(c)} {Hex(d)} {Hex(HandshakeX25519.DeriveSessionKey(a, b, c, d))}";
            Bytes32 key = X25519.GenerateKeyFromPrivateKey(b).PublicKey;
            yield return $"agreement {Hex(a)} {Hex(key)} {Hex(X25519.Agreement(a, key))}";

            byte difficulty = (byte)(i + 1);
            long ticks = this._random.NextInt64();
            yield return string.Create(
                CultureInfo.InvariantCulture, $"work {Hex(a)} {difficulty} {ticks} {ProofOfWorkSolver.SolveChallenge(a.AsSpan(), difficulty, ticks)}");
        }

        for (int i = 0; i < 10; i++)
        {
            Bytes32 secret = new(this.Bytes(32));
            ulong token = i == 0 ? ulong.MaxValue : BinaryPrimitives.ReadUInt64LittleEndian(this.Bytes(8));
            long window = 60_000_000 + i;
            yield return ResumeProof("resume-request", secret, [], token, window);
            yield return ResumeProof("resume-response", secret, "nalix.resume.response"u8, token, window);
        }
    }

    // Nalix keeps SessionResumeProof to itself and takes the window from the clock, so only the HMAC is its own here.
    // Resuming a session of the real host, in the interop tests, checks the message.
    private static string ResumeProof(string kind, Bytes32 secret, ReadOnlySpan<byte> label, ulong token, long window)
    {
        byte[] message = [.. label, .. new byte[16]];
        BinaryPrimitives.WriteUInt64LittleEndian(message.AsSpan(label.Length), token);
        BinaryPrimitives.WriteInt64LittleEndian(message.AsSpan(label.Length + 8), window);
        byte[] proof = new byte[32];
        HmacKeccak256.Compute(secret.AsSpan(), message, proof);
        return string.Create(CultureInfo.InvariantCulture, $"{kind} {Hex(secret)} {token} {window} {Hex(proof)}");
    }

    private static byte[] Header(PacketFlags flags)
    {
        byte[] header = new byte[PacketHeader.Size];
        BinaryPrimitives.WriteUInt16LittleEndian(header, 0x7201);
        header[2] = (byte)flags;
        header[3] = 2;
        BinaryPrimitives.WriteUInt16LittleEndian(header.AsSpan(4), 0x1234);
        return header;
    }

    private byte[] Damage(byte[] data, int from)
    {
        byte[] damaged = this._random.Next(4) == 0 ? data[..this._random.Next(data.Length + 1)] : [.. data];
        if (damaged.Length > from)
        {
            damaged[this._random.Next(from, damaged.Length)] = (byte)this._random.Next(256);
        }
        return damaged;
    }

    private byte[] Bytes(int count)
    {
        byte[] bytes = new byte[count];
        this._random.NextBytes(bytes);
        return bytes;
    }

    // Text of a few different words, which compresses in many short pieces.
    private byte[] Words(int count)
    {
        string[] words = ["nalix ", "native ", "packet ", "the ", "a ", "session ", "of "];
        List<byte> text = [];
        while (text.Count < count)
        {
            text.AddRange(words[this._random.Next(words.Length)].Select(c => (byte)c));
        }
        return [.. text.Take(count)];
    }

    private static string Hex(Bytes32 value) => Hex(value.AsSpan());

    private static string Hex(ReadOnlySpan<byte> data) => data.IsEmpty ? "-" : Convert.ToHexString(data);

    /// <summary>Bytes that are repeated, written as such to keep the files small.</summary>
    private sealed record Payload(byte[] Unit, int Count)
    {
        public byte[] ToArray() => [.. Enumerable.Repeat(this.Unit, this.Count).SelectMany(u => u)];

        public override string ToString() => string.Create(CultureInfo.InvariantCulture, $"{Hex(this.Unit)}*{this.Count}");
    }
}
