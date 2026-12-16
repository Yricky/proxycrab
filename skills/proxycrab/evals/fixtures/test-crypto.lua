-- #display_name: SM4解密
-- Temporary read-only column. Test key/IV only; response is raw SM4-CBC ciphertext.
-- OpenSSL vector: 062b57fe23ecc999ef2152b4e0a3aa29 decrypts to ProxyCrab\0\xff.
if entry.req.uri.path ~= "/proxycrab-skill-eval/crypto" then return nil end
local body = entry.resp.body
if body == nil then return nil end
local data = body:as_bytes()
if data == nil then return nil end
local ok, plaintext = pcall(crypto.decrypt, "sm4-cbc", {
    key = hex.decode("0123456789abcdeffedcba9876543210"),
    iv = hex.decode("000102030405060708090a0b0c0d0e0f"),
    data = data,
    padding = "pkcs7",
})
if not ok then return "decrypt failed" end
-- Return a scalar; Hex also works when plaintext is not valid UTF-8.
return hex.encode(plaintext)
