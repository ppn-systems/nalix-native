// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Reflection;

namespace NxProto.Tests.Conformance;

/// <summary>
/// Reads and writes the member of an object that belongs to a field of the generated code.
/// </summary>
internal static class Members
{
    private const BindingFlags AnyInstance =
        BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.DeclaredOnly | BindingFlags.IgnoreCase;

    public static object? Get(object target, string name) => Find(target.GetType(), name) switch
    {
        PropertyInfo property => property.GetValue(target),
        MemberInfo field => ((FieldInfo)field).GetValue(target)
    };

    public static void Set(object target, string name, Func<Type, object?> create)
    {
        switch (Find(target.GetType(), name))
        {
            case PropertyInfo property:
                property.SetValue(target, create(property.PropertyType));
                break;
            case FieldInfo field:
                field.SetValue(target, create(field.FieldType));
                break;
            default:
                break;
        }
    }

    private static MemberInfo Find(Type type, string name)
    {
        for (Type? current = type; current is not null; current = current.BaseType)
        {
            MemberInfo? found = (MemberInfo?)current.GetProperty(name, AnyInstance) ?? current.GetField(name, AnyInstance);
            if (found is not null)
            {
                return found;
            }
        }
        throw new InvalidOperationException($"'{type}' has no member '{name}'.");
    }
}
