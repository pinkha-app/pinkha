import Foundation

/// Any JSON value, kept as a tree so it can be written back unchanged.
///
/// The Codable mirrors use it to hold a variant this build does not know
/// (`BlockContentFfi.unknown`, `InlineStyleFfi.unknown`): a leaf written by
/// a newer core must still open, and saving it must not lose that variant.
///
/// Integers stay integers: a `u64` id or a count is never rounded through
/// `Double`. Object key order is not kept — serde does not depend on it.
public indirect enum JSONValueFfi: Codable, Equatable, Hashable, Sendable {
    case null
    case bool(Bool)
    case int(Int64)
    case uint(UInt64)
    case double(Double)
    case string(String)
    case array([JSONValueFfi])
    case object([String: JSONValueFfi])

    private struct AnyKey: CodingKey {
        let stringValue: String
        var intValue: Int? { nil }
        init(stringValue: String) { self.stringValue = stringValue }
        init?(intValue: Int) { nil }
    }

    public init(from decoder: Decoder) throws {
        if let keyed = try? decoder.container(keyedBy: AnyKey.self) {
            var object: [String: JSONValueFfi] = [:]
            for key in keyed.allKeys {
                object[key.stringValue] = try keyed.decode(JSONValueFfi.self, forKey: key)
            }
            self = .object(object)
            return
        }
        if var unkeyed = try? decoder.unkeyedContainer() {
            var array: [JSONValueFfi] = []
            while !unkeyed.isAtEnd {
                array.append(try unkeyed.decode(JSONValueFfi.self))
            }
            self = .array(array)
            return
        }
        let single = try decoder.singleValueContainer()
        if single.decodeNil()                              { self = .null }
        else if let v = try? single.decode(Bool.self)      { self = .bool(v) }
        else if let v = try? single.decode(Int64.self)     { self = .int(v) }
        else if let v = try? single.decode(UInt64.self)    { self = .uint(v) }
        else if let v = try? single.decode(Double.self)    { self = .double(v) }
        else                                               { self = .string(try single.decode(String.self)) }
    }

    public func encode(to encoder: Encoder) throws {
        switch self {
        case .object(let object):
            var keyed = encoder.container(keyedBy: AnyKey.self)
            for (key, value) in object {
                try keyed.encode(value, forKey: AnyKey(stringValue: key))
            }
        case .array(let array):
            var unkeyed = encoder.unkeyedContainer()
            for value in array { try unkeyed.encode(value) }
        case .null:
            var single = encoder.singleValueContainer(); try single.encodeNil()
        case .bool(let v):
            var single = encoder.singleValueContainer(); try single.encode(v)
        case .int(let v):
            var single = encoder.singleValueContainer(); try single.encode(v)
        case .uint(let v):
            var single = encoder.singleValueContainer(); try single.encode(v)
        case .double(let v):
            var single = encoder.singleValueContainer(); try single.encode(v)
        case .string(let v):
            var single = encoder.singleValueContainer(); try single.encode(v)
        }
    }

    /// Decodes an externally tagged serde variant this build does not know.
    /// Throws when the value is not shaped like one (`{}`, a number, an
    /// object with several keys): that is corruption, not a newer core.
    public static func unknownVariant(from decoder: Decoder, of typeName: String) throws -> JSONValueFfi {
        let value = try decoder.singleValueContainer().decode(JSONValueFfi.self)
        guard value.variantName != nil else {
            throw DecodingError.dataCorrupted(.init(
                codingPath: decoder.codingPath,
                debugDescription: "Not a \(typeName) variant"))
        }
        return value
    }

    /// The serde variant name this value is tagged with: the string of a
    /// unit variant (`"Divider"`), or the single key of an externally
    /// tagged one (`{"Table": …}`). `nil` for anything else.
    public var variantName: String? {
        switch self {
        case .string(let name):                         return name
        case .object(let object) where object.count == 1: return object.keys.first
        default:                                        return nil
        }
    }
}
