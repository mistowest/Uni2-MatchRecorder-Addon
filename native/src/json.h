#pragma once

#include <cstdint>
#include <string>
#include <utility>
#include <vector>

class Json
{
public:
	enum Type
	{
		Null,
		Bool,
		Number,
		String,
		Array,
		Object
	};

	Type type = Null;
	bool boolValue = false;
	double numberValue = 0.0;
	std::string stringValue;
	std::vector<Json> arrayValue;
	std::vector<std::pair<std::string, Json>> objectValue;

	Json() = default;
	Json(bool value) : type(Bool), boolValue(value) {}
	Json(double value) : type(Number), numberValue(value) {}
	Json(int value) : type(Number), numberValue(static_cast<double>(value)) {}
	Json(int64_t value) : type(Number), numberValue(static_cast<double>(value)) {}
	Json(const std::string& value) : type(String), stringValue(value) {}
	Json(const char* value) : type(String), stringValue(value != nullptr ? value : "") {}

	static Json MakeObject() { Json j; j.type = Object; return j; }
	static Json MakeArray() { Json j; j.type = Array; return j; }
	static Json MakeString(const std::string& value) { return Json(value); }
	static Json MakeNumber(double value) { return Json(value); }
	static Json MakeBool(bool value) { return Json(value); }
	static Json MakeNull() { return Json(); }

	bool IsNull() const { return type == Null; }
	bool IsObject() const { return type == Object; }
	bool IsArray() const { return type == Array; }
	bool IsString() const { return type == String; }
	bool IsNumber() const { return type == Number; }
	bool IsBool() const { return type == Bool; }

	const Json* Get(const char* key) const;
	Json* GetMutable(const char* key);
	void Set(const char* key, Json value);
	std::string GetString(const char* key, const std::string& fallback = std::string()) const;
	double GetNumber(const char* key, double fallback = 0.0) const;
	int GetInt(const char* key, int fallback = 0) const;
	int64_t GetInt64(const char* key, int64_t fallback = 0) const;
	bool GetBool(const char* key, bool fallback = false) const;

	std::string Dump() const;
	static Json Parse(const std::string& text, std::string* error = nullptr);

private:
	static void DumpTo(const Json& value, std::string& out);
	static void DumpString(const std::string& value, std::string& out);
};
