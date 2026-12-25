// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;
using NxProto.Domain;
using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;
using NxProto.Infrastructure.Generators.C;
using NxProto.Infrastructure.Generators.Python;
using NxProto.Infrastructure.Generators.Rust;
using NxProto.Infrastructure.Generators.TypeScript;
using Xunit;

namespace NxProto.Tests.Infrastructure;

/// <summary>
/// The calls that services become in every language.
/// </summary>
public sealed class ServiceGeneratorTests
{
    private static readonly ICodecGenerator[] s_generators =
        [new CCodecGenerator(), new RustCodecGenerator(), new TypeScriptCodecGenerator(), new PythonCodecGenerator()];

    private static readonly PacketSchema s_ask = Packets.Create("Ask", 1);
    private static readonly PacketSchema s_item = Packets.Create("Item", 2, ("IsEndOfStream", new WireType.Scalar(ScalarKind.Bool)));

    private static readonly ServiceSchema s_shop = new("Shop",
    [
        new ServiceCall("FindOne", s_ask, s_item, IsStream: false) { Summary = "About one." },
        new ServiceCall("FindAll", s_ask, s_item, IsStream: true),
        new ServiceCall("Tell", s_ask, null, IsStream: false)
    ])
    {
        Summary = "About the shop."
    };

    [Theory]
    [InlineData("rust", "pub struct ShopClient<'a>(pub &'a nalix::Session);", "/// About the shop.", "/// About one.",
        "#![allow(dead_code, clippy::new_ret_no_self, clippy::wrong_self_convention)]\n",
        "pub fn find_one(&self, message: &Ask) -> nalix::Result<Item> {\n        self.0.request(message)",
        "pub fn find_one_with(&self, message: &Ask, options: &nalix::RequestOptions) -> nalix::Result<Item> {\n        self.0.request_with(message, options)",
        "pub fn find_all(&self, message: &Ask) -> nalix::Result<nalix::PacketStream<Item>> {\n        self.0.stream(message)",
        "pub fn tell_with(&self, message: &Ask, encrypt: bool) -> nalix::Result<u16> {\n        self.0.send_with(message, encrypt)")]
    [InlineData("ts", "export class ShopClient {", "/** About the shop. */", "/** About one. */",
        "import * as p from \"./packets.js\";\n",
        "public findOne(message: p.Ask, options?: nalix.RequestOptions): Promise<p.Item> {\n    return this.#session.request(message, p.Item, options);",
        "public findAll(message: p.Ask, options?: nalix.StreamOptions<p.Item>): AsyncGenerator<p.Item, void, void> {\n    return this.#session.stream(message, p.Item, options);",
        "public tell(message: p.Ask, options?: { encrypt?: boolean }): number {\n    return this.#session.send(message, options);")]
    [InlineData("python", "class ShopClient:\n    \"\"\"About the shop. ", "class AsyncShopClient:\n    \"\"\"About the shop. ", "        \"\"\"About one.\"\"\"\n",
        "    def find_one(self, message: p.Ask, **options: Any) -> p.Item:\n",
        "        return self._session.stream(message, p.Item, **options)\n",
        "    async def find_all(self, message: p.Ask, **options: Any) -> nalix.aio.PacketStream[p.Item]:\n        return await self._session.stream(message, p.Item, **options)\n",
        "    def tell(self, message: p.Ask, **options: Any) -> int:\n        return self._session.send(message, **options)\n")]
    [InlineData("c", "/** About the shop. */", "/** About one. */",
        "nalix_status_t shop_client_find_one(nalix_session_t* session, const Ask* message, uint32_t timeout_ms, Item* reply);",
        "nalix_status_t shop_client_find_all(nalix_session_t* session, const Ask* message, uint32_t inactivity_timeout_ms, nalix_stream_t** out);",
        "nalix_status_t shop_client_tell(nalix_session_t* session, const Ask* message);")]
    public void Services_BecomeCallsInTheClientFile(string language, params string[] expected)
    {
        GeneratedFile client = Find(language).Generate([s_ask, s_item], [s_shop]).First(f => f.Path.Contains("packets_client", StringComparison.Ordinal));

        Assert.All(expected, text => Assert.Contains(text, client.Content, StringComparison.Ordinal));
    }

    [Fact]
    public void Codecs_KnowNothingOfServices() => Assert.All(s_generators, generator =>
    {
        GeneratedFile[] without = [.. generator.Generate([s_ask, s_item])];
        GeneratedFile[] with = [.. generator.Generate([s_ask, s_item], [s_shop])];

        Assert.All(without.Where(f => !f.Path.Contains("packets_client", StringComparison.Ordinal)), file => Assert.Contains(file, with));
    });

    [Theory]
    [InlineData("ts")]
    [InlineData("python")]
    public void WithoutServices_NoFileNeedsAClient(string language)
        => Assert.DoesNotContain(Find(language).Generate([s_ask]), f => f.Path.Contains("packets_client", StringComparison.Ordinal));

    [Theory]
    [InlineData("rust", "type", "r#type")]
    [InlineData("rust", "Self", "self_")]
    [InlineData("ts", "Constructor", "constructor_")]
    [InlineData("python", "From", "from_")]
    [InlineData("python", "Int", "int_")]
    [InlineData("python", "P", "p_")]
    [InlineData("c", "Delete", "shop_client_delete")]
    public void Calls_WithReservedNames_AreEscaped(string language, string name, string expected) => Assert.Contains(
        $" {expected}(",
        Find(language).Generate([s_ask], [Packets.CreateService("Shop", s_ask, name)])
            .First(f => f.Path.Contains("packets_client", StringComparison.Ordinal)).Content,
        StringComparison.Ordinal);

    [Fact]
    public void NamesThatBecomeTheSame_AreRefused() => Assert.All(s_generators, generator =>
    {
        PacketSchema client = Packets.Create("ShopClient", 3);

        Assert.Contains(" become 'find' in the generated code, which has no overloads",
            Refuse(generator, [s_ask], Packets.CreateService("Shop", s_ask, "Find", "Find")), StringComparison.Ordinal);
        Assert.Equal("'ShopClient' and 'ShopClient' have the same name in the generated code",
            Refuse(generator, [s_ask], Packets.CreateService("Shop", s_ask), Packets.CreateService("Shop", s_ask)));
        Assert.Equal("'ShopClient' and 'ShopClient' have the same name in the generated code",
            Refuse(generator, [s_ask, client], Packets.CreateService("Shop", s_ask)));
    });

    [Theory]
    [InlineData("rust", "Find", "FindWith", "Shop: several calls become 'find_with' in the generated code, which has no overloads")]
    [InlineData("python", "UserId", "User_Id", "Shop: several calls become 'user_id' in the generated code, which has no overloads")]
    public void MethodsThatBecomeTheSame_AreRefused(string language, string one, string other, string problem)
        => Assert.Equal(problem, Refuse(Find(language), [s_ask], Packets.CreateService("Shop", s_ask, one, other)));

    [Fact]
    public void TheSecondClassOfPython_IsRefusedOnlyWithServices()
    {
        PythonCodecGenerator python = new();
        PacketSchema packet = Packets.Create("AsyncShopClient", 3);

        Assert.NotEmpty(python.Generate([packet]));
        Assert.StartsWith("AsyncShopClient: the generated code has a type of this name",
            Refuse(python, [packet], Packets.CreateService("Shop", packet)), StringComparison.Ordinal);
    }

    [Theory]
    [InlineData("Session")]
    [InlineData("Promise")]
    [InlineData("AsyncGenerator")]
    [InlineData("nalix")]
    public void Packets_MayBeNamedLikeWhatTheCallsNeed(string name)
    {
        PacketSchema packet = Packets.Create(name, 3);

        Assert.Contains($"(message: p.{name}, options?: nalix.RequestOptions): Promise<p.{name}> {{",
            Find("ts").Generate([packet], [Packets.CreateService("Shop", packet, "Find")]).Single(f => f.Path == "src/packets_client.ts").Content,
            StringComparison.Ordinal);
        Assert.All(s_generators, generator => Assert.NotEmpty(generator.Generate([packet], [Packets.CreateService("Shop", packet, "Find")])));
    }

    private static ICodecGenerator Find(string language) => s_generators.Single(g => g.Id == language);

    private static string Refuse(ICodecGenerator generator, PacketSchema[] packets, params ServiceSchema[] services)
        => Assert.Throws<InvalidContractException>(() => generator.Generate(packets, services)).Problems[0];
}
