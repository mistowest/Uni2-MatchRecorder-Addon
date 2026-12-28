#include "json.h"

#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>

namespace
{
constexpr int kMaxDepth = 64;

void AppendUtf8(std::string& out, uint32_t cp)
{
	if (cp <= 0x7F)
	{
		out.push_back(static_cast<char>(cp));
	}
	else if (cp <= 0x7FF)
	{
		out.push_back(static_cast<char>(0xC0 | (cp >> 6)));
		out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
	}
	else if (cp <= 0xFFFF)
	{
		out.push_back(static_cast<char>(0xE0 | (cp >> 12)));
		out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
		out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
	}
	else
	{
		out.push_back(static_cast<char>(0xF0 | (cp >> 18)));
		out.push_back(static_cast<char>(0x80 | ((cp >> 12) & 0x3F)));
		out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
		out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
	}
}

struct Parser
{
	const char* p = nullptr;
	const char* end = nullptr;
	std::string error;

	void SkipWs()
	{
		while (p < end && (*p == ' ' || *p == '\t' || *p == '\r' || *p == '\n'))
			++p;
	}

	bool Fail(const char* message)
	{
		if (error.empty())
			error = message;
		return false;
	}

	bool ParseHex4(uint32_t& out)
	{
		if (end - p < 4)
			return Fail("truncated unicode escape");
		out = 0;
		for (int i = 0; i < 4; ++i)
		{
			const char c = *p++;
			uint32_t v = 0;
			if (c >= '0' && c <= '9')
				v = static_cast<uint32_t>(c - '0');
			else if (c >= 'a' && c <= 'f')
				v = static_cast<uint32_t>(c - 'a' + 10);
			else if (c >= 'A' && c <= 'F')
				v = static_cast<uint32_t>(c - 'A' + 10);
			else
				return Fail("invalid unicode escape");
			out = (out << 4) | v;
		}
		return true;
	}

	bool ParseString(std::string& out)
	{
		if (p >= end || *p != '"')
			return Fail("expected string");
		++p;
		out.clear();
		while (p < end)
		{
			const unsigned char c = static_cast<unsigned char>(*p++);
			if (c == '"')
				return true;
			if (c < 0x20)
				return Fail("control character in string");
			if (c != '\\')
			{
				out.push_back(static_cast<char>(c));
				continue;
			}

			if (p >= end)
				return Fail("truncated escape");
			const char esc = *p++;
			switch (esc)
			{
			case '"': out.push_back('"'); break;
			case '\\': out.push_back('\\'); break;
			case '/': out.push_back('/'); break;
			case 'b': out.push_back('\b'); break;
			case 'f': out.push_back('\f'); break;
			case 'n': out.push_back('\n'); break;
			case 'r': out.push_back('\r'); break;
			case 't': out.push_back('\t'); break;
			case 'u':
			{
				uint32_t cp = 0;
				if (!ParseHex4(cp))
					return false;
				if (cp >= 0xD800 && cp <= 0xDBFF)
				{
					if (end - p >= 6 && p[0] == '\\' && p[1] == 'u')
					{
						p += 2;
						uint32_t low = 0;
						if (!ParseHex4(low))
							return false;
						if (low >= 0xDC00 && low <= 0xDFFF)
							cp = 0x10000 + ((cp - 0xD800) << 10) + (low - 0xDC00);
						else
							AppendUtf8(out, 0xFFFD);
					}
					else
					{
						cp = 0xFFFD;
					}
				}
				else if (cp >= 0xDC00 && cp <= 0xDFFF)
				{
					cp = 0xFFFD;
				}
				AppendUtf8(out, cp);
				break;
			}
			default:
				return Fail("invalid escape");
			}
		}
		return Fail("unterminated string");
	}

	bool ParseValue(Json& out, int depth)
	{
		if (depth > kMaxDepth)
			return Fail("nesting too deep");
		SkipWs();
		if (p >= end)
			return Fail("unexpected end");
		const char c = *p;
		if (c == '{')
		{
			++p;
			out = Json::MakeObject();
			SkipWs();
			if (p < end && *p == '}')
			{
				++p;
				return true;
			}
			while (true)
			{
				SkipWs();
				std::string key;
				if (!ParseString(key))
					return false;
				SkipWs();
				if (p >= end || *p != ':')
					return Fail("expected ':'");
				++p;
				Json value;
				if (!ParseValue(value, depth + 1))
					return false;
				out.objectValue.emplace_back(std::move(key), std::move(value));
				SkipWs();
				if (p >= end)
					return Fail("unterminated object");
				if (*p == ',')
				{
					++p;
					continue;
				}
				if (*p == '}')
				{
					++p;
					return true;
				}
				return Fail("expected ',' or '}'");
			}
		}
		if (c == '[')
		{
			++p;
			out = Json::MakeArray();
			SkipWs();
			if (p < end && *p == ']')
			{
				++p;
				return true;
			}
			while (true)
			{
				Json value;
				if (!ParseValue(value, depth + 1))
					return false;
				out.arrayValue.push_back(std::move(value));
				SkipWs();
				if (p >= end)
					return Fail("unterminated array");
				if (*p == ',')
				{
					++p;
					continue;
				}
				if (*p == ']')
				{
					++p;
					return true;
				}
				return Fail("expected ',' or ']'");
			}
		}
		if (c == '"')
		{
			std::string s;
			if (!ParseString(s))
				return false;
			out = Json(std::move(s));
			return true;
		}
		if (c == 't' && end - p >= 4 && std::memcmp(p, "true", 4) == 0)
		{
			p += 4;
			out = Json(true);
			return true;
		}
		if (c == 'f' && end - p >= 5 && std::memcmp(p, "false", 5) == 0)
		{
			p += 5;
			out = Json(false);
			return true;
		}
		if (c == 'n' && end - p >= 4 && std::memcmp(p, "null", 4) == 0)
		{
			p += 4;
			out = Json();
			return true;
		}
		if (c == '-' || (c >= '0' && c <= '9'))
		{
			const char* start = p;
			if (*p == '-')
				++p;
			if (p >= end || *p < '0' || *p > '9')
				return Fail("invalid number");
			while (p < end && *p >= '0' && *p <= '9')
				++p;
			if (p < end && *p == '.')
			{
				++p;
				if (p >= end || *p < '0' || *p > '9')
					return Fail("invalid number fraction");
				while (p < end && *p >= '0' && *p <= '9')
					++p;
			}
			if (p < end && (*p == 'e' || *p == 'E'))
			{
				++p;
				if (p < end && (*p == '+' || *p == '-'))
					++p;
				if (p >= end || *p < '0' || *p > '9')
					return Fail("invalid number exponent");
				while (p < end && *p >= '0' && *p <= '9')
					++p;
			}
			std::string tmp(start, p - start);
			char* endPtr = nullptr;
			const double value = std::strtod(tmp.c_str(), &endPtr);
			if (endPtr == nullptr || *endPtr != '\0')
				return Fail("invalid number");
			out = Json(value);
			return true;
		}
		return Fail("unexpected character");
	}
};
}

const Json* Json::Get(const char* key) const
{
	if (type != Object)
		return nullptr;
	for (const auto& kv : objectValue)
	{
		if (kv.first == key)
			return &kv.second;
	}
	return nullptr;
}

Json* Json::GetMutable(const char* key)
{
	if (type != Object)
		return nullptr;
	for (auto& kv : objectValue)
	{
		if (kv.first == key)
			return &kv.second;
	}
	return nullptr;
}

void Json::Set(const char* key, Json value)
{
	if (type != Object)
	{
		type = Object;
		objectValue.clear();
	}
	for (auto& kv : objectValue)
	{
		if (kv.first == key)
		{
			kv.second = std::move(value);
			return;
		}
	}
	objectValue.emplace_back(key, std::move(value));
}

std::string Json::GetString(const char* key, const std::string& fallback) const
{
	const Json* v = Get(key);
	if (v == nullptr || v->type != String)
		return fallback;
	return v->stringValue;
}

double Json::GetNumber(const char* key, double fallback) const
{
	const Json* v = Get(key);
	if (v == nullptr || v->type != Number)
		return fallback;
	return v->numberValue;
}

int Json::GetInt(const char* key, int fallback) const
{
	const Json* v = Get(key);
	if (v == nullptr || v->type != Number)
		return fallback;
	return static_cast<int>(v->numberValue);
}

int64_t Json::GetInt64(const char* key, int64_t fallback) const
{
	const Json* v = Get(key);
	if (v == nullptr || v->type != Number)
		return fallback;
	return static_cast<int64_t>(v->numberValue);
}

bool Json::GetBool(const char* key, bool fallback) const
{
	const Json* v = Get(key);
	if (v == nullptr)
		return fallback;
	if (v->type == Bool)
		return v->boolValue;
	if (v->type == Number)
		return v->numberValue != 0.0;
	return fallback;
}

void Json::DumpString(const std::string& value, std::string& out)
{
	out.push_back('"');
	for (unsigned char c : value)
	{
		switch (c)
		{
		case '"': out += "\\\""; break;
		case '\\': out += "\\\\"; break;
		case '\b': out += "\\b"; break;
		case '\f': out += "\\f"; break;
		case '\n': out += "\\n"; break;
		case '\r': out += "\\r"; break;
		case '\t': out += "\\t"; break;
		default:
			if (c < 0x20)
			{
				char buf[8];
				std::snprintf(buf, sizeof(buf), "\\u%04x", static_cast<unsigned>(c));
				out += buf;
			}
			else
			{
				out.push_back(static_cast<char>(c));
			}
			break;
		}
	}
	out.push_back('"');
}

void Json::DumpTo(const Json& value, std::string& out)
{
	switch (value.type)
	{
	case Null:
		out += "null";
		break;
	case Bool:
		out += value.boolValue ? "true" : "false";
		break;
	case Number:
	{
		double v = value.numberValue;
		if (!std::isfinite(v))
		{
			out += "0";
			break;
		}
		if (v == 0.0)
		{
			out += "0";
			break;
		}
		const double intPart = std::floor(v);
		if (v == intPart && std::fabs(v) < 9007199254740992.0)
		{
			char buf[40];
			std::snprintf(buf, sizeof(buf), "%.0f", v);
			out += buf;
		}
		else
		{
			char buf[64];
			std::snprintf(buf, sizeof(buf), "%.6f", v);
			std::string s(buf);
			while (!s.empty() && s.back() == '0')
				s.pop_back();
			if (!s.empty() && s.back() == '.')
				s.push_back('0');
			out += s;
		}
		break;
	}
	case String:
		DumpString(value.stringValue, out);
		break;
	case Array:
		out.push_back('[');
		for (size_t i = 0; i < value.arrayValue.size(); ++i)
		{
			if (i > 0)
				out.push_back(',');
			DumpTo(value.arrayValue[i], out);
		}
		out.push_back(']');
		break;
	case Object:
		out.push_back('{');
		for (size_t i = 0; i < value.objectValue.size(); ++i)
		{
			if (i > 0)
				out.push_back(',');
			DumpString(value.objectValue[i].first, out);
			out.push_back(':');
			DumpTo(value.objectValue[i].second, out);
		}
		out.push_back('}');
		break;
	}
}

std::string Json::Dump() const
{
	std::string out;
	out.reserve(256);
	DumpTo(*this, out);
	return out;
}

Json Json::Parse(const std::string& text, std::string* error)
{
	Parser parser;
	parser.p = text.data();
	parser.end = text.data() + text.size();
	Json result;
	if (!parser.ParseValue(result, 0))
	{
		if (error != nullptr)
			*error = parser.error;
		return Json();
	}
	parser.SkipWs();
	if (parser.p != parser.end)
	{
		if (error != nullptr)
			*error = "trailing characters";
		return Json();
	}
	return result;
}
