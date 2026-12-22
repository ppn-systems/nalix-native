// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Reflection;
using NxProto.Application;
using NxProto.Domain.Contracts;

namespace NxProto.Infrastructure.Contracts;

/// <summary>
/// Reads contracts from a compiled assembly. Its dependencies must be next to it.
/// </summary>
public sealed class AssemblyContractReader : IContractReader
{
    private const BindingFlags DeclaredInstance =
        BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.DeclaredOnly;

    private const BindingFlags AnyStatic = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Static;

    /// <inheritdoc/>
    public bool CanRead(string path) => Path.GetExtension(path).Equals(".dll", StringComparison.OrdinalIgnoreCase);

    /// <inheritdoc/>
    public Task<IReadOnlyList<PacketContract>> ReadAsync(string path, CancellationToken cancellationToken = default)
        => Task.FromResult<IReadOnlyList<PacketContract>>([.. LoadTypes(path).Where(IsPacket).Select(Read)]);

    /// <summary>Reads the contract of one packet class.</summary>
    public static PacketContract Read(Type type)
    {
        ArgumentNullException.ThrowIfNull(type);
        return new PacketContract(type.Name, type.FullName ?? type.Name, ReadOpcode(type), [.. ReadMembers(type)]);
    }

    /// <summary>Describes a type as contracts mention it.</summary>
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

    private static Type[] LoadTypes(string path)
    {
        try
        {
            return Assembly.LoadFrom(Path.GetFullPath(path)).GetTypes();
        }
        catch (Exception ex) when (ex is ReflectionTypeLoadException or FileNotFoundException && File.Exists(path))
        {
            throw new InvalidOperationException(
                $"'{path}' depends on assemblies that are not next to it: publish its project, or read the project instead.", ex);
        }
    }

    private static bool IsPacket(Type type) => !type.IsAbstract && !type.IsInterface && !type.IsGenericType
        && FindAttribute(type, NalixAttributes.Packet) is not null;

    private static ushort ReadOpcode(Type type)
    {
        object? attribute = FindAttribute(type, NalixAttributes.PacketOpcode)?.ConstructorArguments.FirstOrDefault().Value;
        return OpcodeConvention.Choose(OpcodeConvention.MemberNames
            .Select(name => type.GetProperty(name, AnyStatic)?.GetValue(null) ?? type.GetField(name, AnyStatic)?.GetValue(null))
            .Prepend(attribute));
    }

    private static IEnumerable<ContractMember> ReadMembers(Type type)
    {
        for (Type? current = type; current is not null && current != typeof(object); current = current.BaseType)
        {
            foreach (MemberInfo member in current.GetMembers(DeclaredInstance))
            {
                Type? memberType = member switch
                {
                    FieldInfo field => field.FieldType,
                    PropertyInfo property => property.PropertyType,
                    _ => null
                };
                if (memberType is null || FindAttribute(member, NalixAttributes.SerializeIgnore) is not null)
                {
                    continue;
                }

                CustomAttributeData? header = FindAttribute(member, NalixAttributes.SerializeHeader);
                if ((header ?? FindAttribute(member, NalixAttributes.SerializeOrder)) is { } attribute)
                {
                    int order = attribute.ConstructorArguments is [{ Value: int value }, ..] ? value : 0;
                    yield return new ContractMember(member.Name, Describe(memberType), order, header is not null);
                }
            }
        }
    }

    private static CustomAttributeData? FindAttribute(MemberInfo member, string attribute)
        => member.CustomAttributes.FirstOrDefault(a => NalixAttributes.Is(a.AttributeType.Name, attribute));
}
