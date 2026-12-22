// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Reflection;
using NXProto.Core.Contracts;
using NXProto.Core.Models;

namespace NXProto.Engine.Analysis;

/// <summary>
/// Reads packet contracts from a compiled assembly.
/// </summary>
public sealed class ReflectionAssemblyAnalyzer : IContractAnalyzer
{
    private const BindingFlags DeclaredInstance =
        BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.DeclaredOnly;

    /// <inheritdoc/>
    public Task<IReadOnlyList<PacketSchema>> AnalyzeAsync(string targetPath, CancellationToken ct = default)
    {
        ArgumentNullException.ThrowIfNull(targetPath);

        PacketSchemaBuilder builder = new();
        foreach (Type type in Load(targetPath).Where(IsPacket))
        {
            ct.ThrowIfCancellationRequested();
            builder.Add(type.Name, type.FullName ?? type.Name, OpCodeEvaluator.Evaluate(type), ReadMembers(type));
        }

        return Task.FromResult<IReadOnlyList<PacketSchema>>(builder.Build());
    }

    /// <summary>Describes a runtime type.</summary>
    public static ContractType Describe(Type type)
    {
        ArgumentNullException.ThrowIfNull(type);

        if (type.IsEnum)
        {
            return Describe(Enum.GetUnderlyingType(type));
        }

        if (type.IsSZArray)
        {
            return new ContractType(ContractType.Array, Describe(type.GetElementType()!));
        }

        string name = type.Name.Split('`')[0];
        string fullName = string.IsNullOrEmpty(type.Namespace) ? name : $"{type.Namespace}.{name}";
        return new ContractType(fullName, [.. type.GetGenericArguments().Select(Describe)]);
    }

    private static Type[] Load(string path)
    {
        try
        {
            return Assembly.LoadFrom(path).GetTypes();
        }
        catch (Exception ex) when (ex is ReflectionTypeLoadException or FileNotFoundException && File.Exists(path))
        {
            throw new InvalidOperationException(
                $"'{path}' depends on assemblies that are not next to it: publish its project, or analyze the project instead.", ex);
        }
    }

    private static bool IsPacket(Type type) => !type.IsAbstract && !type.IsInterface && !type.IsGenericType
        && type.CustomAttributes.Any(a => a.AttributeType.Name is "PacketAttribute" or "Packet");

    private static IEnumerable<ContractMember> ReadMembers(Type type)
    {
        for (Type? current = type; current is not null && current != typeof(object); current = current.BaseType)
        {
            foreach (MemberInfo member in current.GetMembers(DeclaredInstance))
            {
                Type? memberType = member switch
                {
                    FieldInfo f => f.FieldType,
                    PropertyInfo p => p.PropertyType,
                    _ => null
                };
                if (memberType is null || Find(member, "SerializeIgnore") is not null)
                {
                    continue;
                }

                CustomAttributeData? header = Find(member, "SerializeHeader");
                if ((header ?? Find(member, "SerializeOrder")) is { } attribute)
                {
                    int order = attribute.ConstructorArguments is [{ Value: int value }, ..] ? value : 0;
                    yield return new ContractMember(member.Name, Describe(memberType), order, header is not null);
                }
            }
        }
    }

    private static CustomAttributeData? Find(MemberInfo member, string attribute) => member.CustomAttributes
        .FirstOrDefault(a => a.AttributeType.Name == attribute || a.AttributeType.Name == attribute + "Attribute");
}
