use super::{ColumnEvaluator, MEMORY_LIMIT, safe_lua};

fn check(source: &str) {
    let (lua, _) = safe_lua().unwrap();
    lua.load(source).exec().unwrap();
}

#[test]
fn crypto_sha512_digest_and_hmac_match_standard_vectors_and_block_size() {
    // FIPS 180-4 / RFC 4231 plus independent Python hashlib/hmac reference results.
    check(
        r#"
        local digests = {
            {'', 'cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e'},
            {'abc', 'ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f'},
            {string.char(0,255,128)..'abc', '54b6bcdf73d3b14187b99fb4645a158bedb464bc6a10f8df3120f88182892456ad84334d8c90601f5a9478af92c2205899c8ea55dc5bcd5b3e65df5ebfb4fb50'},
        }
        for _, v in ipairs(digests) do
            for _, data in ipairs({v[1],bytes.view(v[1])}) do
                local result = crypto.digest('sha512',data)
                assert(type(result) == 'userdata' and #result == 64)
                assert(hex.encode(result) == v[2])
            end
        end
        local hmacs = {
            {string.rep(string.char(11),20),'Hi There',
             '87aa7cdea5ef619d4ff0b4241a1d6cb02379f4e2ce4ec2787ad0b30545e17cdedaa833b7d6b8a702038b274eaea3f4e4be9d914eeb61f1702e696c203a126854'},
            {string.rep(string.char(170),131),'Test Using Larger Than Block-Size Key - Hash Key First',
             '80b24263c7c1a3ebb71493c1dd7be8b49b46d1f41b4aeec1121b013783f8f3526b56d037e05f2598bd0fd2215d6a1e5295e64f73f63f0aec8b915a985d786598'},
            {'','', 'b936cee86c9f87aa5d3c6f2e84cb5a4239a5fe50480a6ec66b70ab5b1f4ac6730c6c515421b327ec1d69402e53dfb49ad7381eb067b338fd7b0cb22247225d47'},
            {string.rep('k',65),'test',
             '3a85cfc5841084f25b431fbe6850a70050f0d5365ecda8ba2e5c0548091190e0012371b95320d07d426e544c376964fddfc6e805252952653194959717dc4127'},
        }
        for _, v in ipairs(hmacs) do
            for _, key in ipairs({v[1],bytes.view('!'..v[1]..'!'):sub(2,-2)}) do
                local result = crypto.hmac('sha512',{key=key,data=bytes.view(v[2])})
                assert(type(result) == 'userdata' and #result == 64)
                assert(hex.encode(result) == v[3])
            end
        end
        local long = string.rep('k',129)
        assert(hex.encode(crypto.hmac('sha512',{key=long,data='test'})) ==
            hex.encode(crypto.hmac('sha512',{key=crypto.digest('sha512',long),data='test'})))
        assert(hex.encode(crypto.hmac('sha512',{key='',data='test'})) ==
            hex.encode(crypto.hmac('sha512',{key=string.rep(string.char(0),128),data='test'})))
        "#,
    );
}

#[test]
fn crypto_digest_matches_standard_and_binary_test_vectors() {
    // SHA-256 and GB/T 32905 SM3 examples; all results independently checked with OpenSSL.
    check(
        r#"
        local vectors = {
            {'', 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
                 '1ab21d8355cfa17f8e61194831e81a8f22bec8c728fefb747ed035eb5082aa2b'},
            {'abc', 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
                    '66c7f0f462eeedd9d1f2d46bdc10e4e24167c4875cf2f7a2297da02b8f4ba8e0'},
            {string.rep('abcd',16), '625b41490b883891943c5fa54ad45d7c900b9b6e91e159334e320b1f5215a209',
                                   'debe9ff92275b8a138604889c18e5a4d6fdb70e5387e5765293dcba39c0c5732'},
            {string.char(0,255,128)..'abc', 'cd9452b895ac632d4183e52597b6307fb8895f1d04390f5ea77d29d5d26d7c3a',
                                          '1ae09fab8996247c8df45d35b6c441d4e9421a51e409cd7c84faa7a8d27feb93'},
        }
        for _, v in ipairs(vectors) do
            for i, algorithm in ipairs({'sha256','sm3'}) do
                for _, data in ipairs({v[1], bytes.view(v[1])}) do
                    local result = crypto.digest(algorithm,data)
                    assert(type(result) == 'userdata' and #result == 32)
                    assert(hex.encode(result) == v[i+1])
                end
            end
        end
        local view = bytes.view('!abc!'):sub(2,4)
        view[1] = 0
        local result = crypto.digest('sha256',view)
        assert(hex.encode(result) == hex.encode(crypto.digest('sha256',string.char(0)..'bc')))
        view[1] = 97
        assert(hex.encode(result) ~= hex.encode(crypto.digest('sha256',view)))
        assert(view:to_string() == 'abc')
        "#,
    );
}

#[test]
fn crypto_digest_hmac_matches_rfc4231_and_openssl_for_short_long_empty_and_binary_keys() {
    check(
        r#"
        local vectors = {
            {string.rep(string.char(11),20), 'Hi There',
             'b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7',
             '51b00d1fb49832bfb01c3ce27848e59f871d9ba938dc563b338ca964755cce70'},
            {string.rep(string.char(170),131), 'Test Using Larger Than Block-Size Key - Hash Key First',
             '60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54',
             'b4fd844e13342002f0b2e0690ea7741f1497d993a70494cea601e657bedf67a0'},
            {'','', 'b613679a0814d9ec772f95d778c35fc5ff1697c493715653c6c712144292c5ad',
                    '0d23f72ba15e9c189a879aefc70996b06091de6e64d31b7a84004356dd915261'},
            {string.char(0,255)..'key',string.char(0,255,128)..'abc',
             '3826f3d6f094fccc4e704fb6ac50b542ec9cdce24218b70f8ca667e11462dbcf',
             '96cbd8ec8c2b0ba5aa31216a1c3587b163431d029efe160d5eb95009803285e6'},
        }
        for _, v in ipairs(vectors) do
            for i, algorithm in ipairs({'sha256','sm3'}) do
                for _, key in ipairs({v[1],bytes.view('!'..v[1]..'!'):sub(2,-2)}) do
                    local result = crypto.hmac(algorithm,{key=key,data=bytes.view(v[2])})
                    assert(type(result) == 'userdata' and #result == 32)
                    assert(hex.encode(result) == v[i+2])
                end
            end
        end
        for _, algorithm in ipairs({'sha256','sm3'}) do
            local long = string.rep('k',65)
            assert(hex.encode(crypto.hmac(algorithm,{key=long,data='test'})) ==
                hex.encode(crypto.hmac(algorithm,{key=crypto.digest(algorithm,long),data='test'})))
            assert(hex.encode(crypto.hmac(algorithm,{key='',data='test'})) ==
                hex.encode(crypto.hmac(algorithm,{key=string.rep(string.char(0),64),data='test'})))
        end
        "#,
    );
}

#[test]
fn crypto_digest_and_hmac_require_exact_names_binary_inputs_and_read_only_functions() {
    check(
        r#"
        assert(type(crypto.digest) == 'function' and type(crypto.hmac) == 'function')
        for _, name in ipairs({'SHA256','sha-256','SHA512','sha-512','SM3','hmac-sha256','hmac-sha512','md5','',256,false,{}}) do
            assert(not pcall(crypto.digest,name,'abc'))
            assert(not pcall(crypto.hmac,name,{key='key',data='abc'}))
        end
        assert(not pcall(crypto.digest))
        assert(not pcall(crypto.hmac))
        for _, algorithm in ipairs({'sha256','sha512','sm3'}) do
            assert(not pcall(crypto.digest,algorithm))
            assert(not pcall(crypto.hmac,algorithm))
            assert(not pcall(crypto.hmac,algorithm,{}))
            assert(not pcall(crypto.hmac,algorithm,{key='key'}))
            assert(not pcall(crypto.hmac,algorithm,{data='abc'}))
            for _, data in ipairs({false,42,{}}) do
                assert(not pcall(crypto.digest,algorithm,data))
                assert(not pcall(crypto.hmac,algorithm,{key='key',data=data}))
                assert(not pcall(crypto.hmac,algorithm,{key=data,data='abc'}))
            end
        end
        assert(not pcall(function() crypto.digest = false end))
        assert(not pcall(rawset,crypto,'hmac',false))
        assert(#crypto.digest('sm3','') == 32 and #crypto.hmac('sm3',{key='',data=''}) == 32)
        "#,
    );
}

#[test]
fn crypto_digest_and_hmac_obey_shared_memory_input_and_work_limits() {
    let (lua, _) = safe_lua().unwrap();
    let file = tempfile::NamedTempFile::new().unwrap();
    file.as_file().set_len((MEMORY_LIMIT + 1) as u64).unwrap();
    lua.globals()
        .set(
            "large",
            super::bytes::Source::file(file.path())
                .unwrap()
                .view(&lua)
                .unwrap(),
        )
        .unwrap();
    lua.load(
        r#"
        for _, algorithm in ipairs({'sha256','sha512','sm3'}) do
            local ok, _, partial = pcall(crypto.digest,algorithm,large)
            assert(not ok and partial == nil)
            assert(not pcall(crypto.hmac,algorithm,{key=large,data=''}))
            assert(not pcall(crypto.hmac,algorithm,{key='',data=large}))
        end
        small = large:sub(1,1024*1024)
    "#,
    )
    .exec()
    .unwrap();
    let digest: mlua::Function = lua.load("return crypto.digest").eval().unwrap();
    let small: mlua::Value = lua.globals().get("small").unwrap();
    // The native materialization buffer must not escape the remaining Lua budget.
    let reserve =
        super::bytes::Charge::new(&lua, MEMORY_LIMIT - lua.used_memory() - 64 * 1024).unwrap();
    assert!(
        digest
            .call::<mlua::Value>(("sha256", small.clone()))
            .unwrap_err()
            .to_string()
            .contains("memory budget")
    );
    drop(reserve);
    lua.gc_collect().unwrap();
    assert!(digest.call::<mlua::Value>(("sha256", small)).is_ok());
    let hmac: mlua::Function = lua.load("return crypto.hmac").eval().unwrap();
    let options = lua.create_table().unwrap();
    options
        .set("key", lua.create_string(vec![b'k'; 2048]).unwrap())
        .unwrap();
    options
        .set("data", lua.create_string(vec![b'd'; 2048]).unwrap())
        .unwrap();
    let counter = lua.app_data_ref::<super::InstructionCounter>().unwrap();
    counter.reset();
    counter.add(super::INSTRUCTION_LIMIT - 3);
    drop(counter);
    assert!(
        hmac.call::<mlua::Value>(("sm3", options))
            .unwrap_err()
            .to_string()
            .contains("work limit")
    );
}

#[test]
fn hex_round_trips_binary_views_and_rejects_noncanonical_input() {
    check(
        r#"
        assert(hex.encode(string.char(0, 127, 128, 255)) == '007f80ff')
        local data = hex.decode('007F80fF')
        assert(type(data) == 'userdata' and data:to_string() == string.char(0,127,128,255))
        assert(hex.encode(data:sub(2, 3)) == '7f80')
        assert(hex.encode('') == '' and #hex.decode('') == 0)
        for _, text in ipairs({'0', '001', '0x00', '00 ', '00\n', ' 00', 'gg', 'é', '０１'}) do
            assert(not pcall(hex.decode, text), text)
        end
        for _, value in ipairs({false, 42, {}, bytes.view('00')}) do
            assert(not pcall(hex.decode, value))
        end
        assert(not pcall(hex.encode, 42))
        assert(not pcall(hex.encode, {}))
        assert(not pcall(hex.decode))
        "#,
    );
}

#[test]
fn crypto_matches_nist_aes_cbc_and_ecb_vectors_for_all_key_sizes() {
    // NIST SP 800-38A F.1/F.2: four raw blocks, plus PKCS7's mandatory extra block.
    check(
        r#"
        local plain = hex.decode('6bc1bee22e409f96e93d7e117393172a' ..
            'ae2d8a571e03ac9c9eb76fac45af8e51' ..
            '30c81c46a35ce411e5fbc1191a0a52ef' ..
            'f69f2445df4f9b17ad2b417be66c3710')
        local iv = hex.decode('000102030405060708090a0b0c0d0e0f')
        local vectors = {
            {128, '2b7e151628aed2a6abf7158809cf4f3c',
             '7649abac8119b246cee98e9b12e9197d5086cb9b507219ee95db113a917678b2' ..
             '73bed6b8e3c1743b7116e69e222295163ff1caa1681fac09120eca307586e1a7',
             '3ad77bb40d7a3660a89ecaf32466ef97f5d3d58503b9699de785895a96fdbaaf' ..
             '43b1cd7f598ece23881b00e3ed0306887b0c785e27e8ad3f8223207104725dd4'},
            {192, '8e73b0f7da0e6452c810f32b809079e562f8ead2522c6b7b',
             '4f021db243bc633d7178183a9fa071e8b4d9ada9ad7dedf4e5e738763f69145a' ..
             '571b242012fb7ae07fa9baac3df102e008b0e27988598881d920a9e64f5615cd',
             'bd334f1d6e45f25ff712a214571fa5cc974104846d0ad3ad7734ecb3ecee4eef' ..
             'ef7afd2270e2e60adce0ba2face6444e9a4b41ba738d6c72fb16691603c18e0e'},
            {256, '603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4',
             'f58c4c04d6e5f1ba779eabfb5f7bfbd69cfc4e967edb808d679f777bc6702c7d' ..
             '39f23369a9d9bacfa530e26304231461b2eb05e2c39be9fcda6c19078c6a9d1b',
             'f3eed1bdb5d2a03c064b5a7e3db181f8591ccb10d410ed26dc5ba74a31362870' ..
             'b6ed21b99ca6f4f9f153e7b1beafed1d23304b7a39f9f3ff067d8d8f9e24ecc7'},
        }
        -- Complete PKCS7 final blocks independently checked with OpenSSL enc.
        local final_blocks = {
            ['aes-128-cbc']='8cb82807230e1321d3fae00d18cc2012',
            ['aes-128-ecb']='a254be88e037ddd9d79fb6411c3f9df8',
            ['aes-192-cbc']='612ccd79224b350935d45dd6a98f8176',
            ['aes-192-ecb']='daa0af074bd8083c8a32d4fc563c55cc',
            ['aes-256-cbc']='3f461796d6b0d6b2e0c2a72b4d80e644',
            ['aes-256-ecb']='4c45dfb3b3b484ec35b0512dc8c1c4d6',
        }
        for _, v in ipairs(vectors) do
            for _, mode in ipairs({'cbc', 'ecb'}) do
                local algorithm = 'aes-' .. v[1] .. '-' .. mode
                local opts = {key=hex.decode(v[2]), data=plain, padding='pkcs7'}
                if mode == 'cbc' then opts.iv = iv end
                local encrypted = crypto.encrypt(algorithm, opts)
                assert(#encrypted == 80)
                local expected = v[mode == 'cbc' and 3 or 4] .. final_blocks[algorithm]
                assert(hex.encode(encrypted) == expected, algorithm)
                opts.data = hex.decode(expected)
                assert(crypto.decrypt(algorithm, opts):to_string() == plain:to_string(), algorithm)
            end
        end
        "#,
    );
}

#[test]
fn crypto_matches_sm4_standard_block_vector_and_cbc_chaining() {
    // GB/T 32907 standard single-block example; zero IV gives the same first CBC block.
    check(
        r#"
        local key = hex.decode('0123456789abcdeffedcba9876543210')
        local expected = '681edf34d206965e86b3e94f536e4246'
        local openssl = {cbc='062b57fe23ecc999ef2152b4e0a3aa29', ecb='d20e778aab497628a6f60eb3e360a497'}
        for _, mode in ipairs({'cbc', 'ecb'}) do
            local opts = {key=key, data=key:clone(), padding='pkcs7'}
            if mode == 'cbc' then opts.iv = bytes.new(16) end
            local encrypted = crypto.encrypt('sm4-' .. mode, opts)
            assert(#encrypted == 32 and hex.encode(encrypted:sub(1,16)) == expected)
            opts.data = encrypted
            assert(crypto.decrypt('sm4-' .. mode, opts):to_string() == key:to_string())
            opts.data = 'ProxyCrab' .. string.char(0,255)
            if mode == 'cbc' then opts.iv = hex.decode('000102030405060708090a0b0c0d0e0f') end
            assert(hex.encode(crypto.encrypt('sm4-' .. mode, opts)) == openssl[mode])
            opts.data = hex.decode(openssl[mode])
            assert(crypto.decrypt('sm4-' .. mode, opts):to_string() == 'ProxyCrab' .. string.char(0,255))
        end
        "#,
    );
}

#[test]
fn crypto_round_trips_empty_partial_and_aligned_binary_inputs_without_mutation() {
    check(
        r#"
        for _, algorithm in ipairs({'aes-128-cbc', 'aes-128-ecb', 'aes-192-cbc',
            'aes-192-ecb', 'aes-256-cbc', 'aes-256-ecb', 'sm4-cbc', 'sm4-ecb'}) do
            local key_len = algorithm:find('192') and 24 or algorithm:find('256') and 32 or 16
            for _, size in ipairs({0,1,15,16,17,31,32,257}) do
                local text = string.rep(string.char(0,255), size):sub(1,size)
                local source = bytes.view(text)
                local opts = {key=string.rep('k',key_len), data=source, padding='pkcs7'}
                if algorithm:sub(-3) == 'cbc' then opts.iv = string.rep('i',16) end
                local encrypted = crypto.encrypt(algorithm, opts)
                assert(type(encrypted) == 'userdata' and #encrypted == (size // 16 + 1) * 16)
                assert(source:to_string() == text)
                opts.data = encrypted:to_string()
                local plain = crypto.decrypt(algorithm, opts)
                assert(plain:to_string() == text)
                if size > 0 then source[1] = 42; assert(plain:to_string() == text) end
            end
        end
        "#,
    );
}

#[test]
fn crypto_requires_exact_names_padding_key_and_iv_and_never_returns_partial_output() {
    check(
        r#"
        local good = {key=string.rep('k',16), iv=string.rep('i',16), data='test', padding='pkcs7'}
        for _, fn in ipairs({crypto.encrypt, crypto.decrypt}) do
            for _, name in ipairs({'aes', 'AES-128-CBC', 'aes-128-gcm', 'sm4', 'des-cbc', '', 128}) do
                assert(not pcall(fn, name, good))
            end
            assert(not pcall(fn, 'aes-128-cbc'))
            assert(not pcall(fn, 'aes-128-cbc', false))
            for _, change in ipairs({{'padding', false}, {'padding', 'PKCS7'}, {'padding', 'none'},
                {'padding', 7}, {'key', 'short'}, {'key', string.rep('k',17)},
                {'key', string.rep('k',24)}, {'iv',''}, {'iv',string.rep('i',15)},
                {'iv',string.rep('i',17)}, {'data',false}, {'data', {}}}) do
                local opts = {}; for k,v in pairs(good) do opts[k] = v end
                opts[change[1]] = change[2]
                local ok, err, partial = pcall(fn, 'aes-128-cbc', opts)
                assert(not ok and err ~= nil and partial == nil)
            end
            for _, field in ipairs({'padding','key','iv','data'}) do
                local opts = {}; for k,v in pairs(good) do opts[k] = v end
                opts[field] = nil
                assert(not pcall(fn, 'aes-128-cbc', opts), field)
            end
            for _, iv in ipairs({'', false, string.rep('i',16), bytes.new(0)}) do
                assert(not pcall(fn,'aes-128-ecb',{key=good.key,iv=iv,data='',padding='pkcs7'}))
            end
        end
        for _, data in ipairs({'', 'x', string.rep('x',15), string.rep('x',17)}) do
            assert(not pcall(crypto.decrypt,'aes-128-cbc',
                {key=good.key,iv=good.iv,data=data,padding='pkcs7'}))
        end
        -- NIST raw ECB block decrypts to an unpadded block ending in 0x2a.
        local ok, err = pcall(crypto.decrypt,'aes-128-ecb',{
            key=hex.decode('2b7e151628aed2a6abf7158809cf4f3c'),
            data=hex.decode('3ad77bb40d7a3660a89ecaf32466ef97'),padding='pkcs7'})
        assert(not ok and tostring(err):find('PKCS7'))
        "#,
    );
}

#[test]
fn crypto_and_hex_modules_are_read_only_even_against_rawset() {
    check(
        r#"
        for _, module in ipairs({crypto, hex}) do
            assert(not pcall(function() module.encrypt = false end))
            assert(not pcall(rawset, module, 'encode', false))
            assert(not pcall(setmetatable, module, {}))
        end
        assert(hex.encode('a') == '61')
        "#,
    );
    let evaluator = ColumnEvaluator::new("return hex.encode('a')", "hex").unwrap();
    let entry = super::tests::entry();
    for _ in 0..2 {
        assert_eq!(
            evaluator
                .evaluate_with_bodies(&entry, super::CaptureBodyAccess::unavailable())
                .unwrap(),
            "61"
        );
    }
}

#[test]
fn crypto_and_hex_native_allocations_and_work_obey_shared_limits() {
    let (lua, _) = safe_lua().unwrap();
    let file = tempfile::NamedTempFile::new().unwrap();
    file.as_file().set_len((MEMORY_LIMIT + 1) as u64).unwrap();
    lua.globals()
        .set(
            "large",
            super::bytes::Source::file(file.path())
                .unwrap()
                .view(&lua)
                .unwrap(),
        )
        .unwrap();
    for source in [
        "hex.encode(large)",
        "crypto.encrypt('sm4-ecb',{key=string.rep('k',16),data=large,padding='pkcs7'})",
        "crypto.decrypt('aes-128-ecb',{key=string.rep('k',16),data=large,padding='pkcs7'})",
        "hex.encode(string.rep('a',5*1024*1024))",
        "hex.decode(string.rep('00',6*1024*1024))",
        "crypto.encrypt('aes-128-ecb',{key=string.rep('k',16),data=string.rep('a',6*1024*1024),padding='pkcs7'})",
    ] {
        assert!(lua.load(source).exec().is_err(), "{source}");
        lua.gc_collect().unwrap();
    }
    assert!(
        lua.load("for i=1,1000000 do hex.encode('a') end")
            .exec()
            .is_err()
    );
}

#[test]
fn crypto_skill_fixture_decrypts_a_captured_body_without_saving_or_mutating_it() {
    use super::{CaptureBodyAccess, CaptureOutcome, FilterEvaluator, HeaderValues, ResponseData};
    use crate::storage::{BodySource, BodySourceData};

    let source = include_str!("../../../../skills/proxycrab/evals/fixtures/test-crypto.lua");
    let evaluator = ColumnEvaluator::new(source, "crypto").unwrap();
    let mut entry = super::tests::entry();
    entry.request.uri = "https://example.com/proxycrab-skill-eval/crypto".into();
    entry.response = Some(ResponseData {
        status: 200,
        version: "HTTP/1.1".into(),
        headers: HeaderValues::new(),
    });
    entry.outcome = CaptureOutcome::Success;
    let ciphertext = hex::decode("062b57fe23ecc999ef2152b4e0a3aa29").unwrap();
    let bodies = CaptureBodyAccess::new(move |_| {
        Ok(Some(BodySource {
            data: BodySourceData::Bytes(ciphertext.clone()),
            path: None,
            stored_size: 16,
            content_type: Some("application/octet-stream".into()),
            content_encodings: vec![],
        }))
    });
    for _ in 0..2 {
        assert_eq!(
            evaluator
                .evaluate_with_bodies(&entry, bodies.clone())
                .unwrap(),
            "50726f78794372616200ff"
        );
    }
    let filter = FilterEvaluator::new(
        &source.replace(
            "return hex.encode(plaintext)",
            "return hex.encode(plaintext) == '50726f78794372616200ff'",
        ),
        "crypto",
    )
    .unwrap();
    assert!(filter.evaluate_with_bodies("", &entry, bodies).unwrap());
    assert_eq!(
        evaluator
            .evaluate_with_bodies(&entry, CaptureBodyAccess::unavailable())
            .unwrap(),
        ""
    );
}

#[test]
fn crypto_digest_skill_fixture_reads_captured_binary_bodies_and_reuses_results_safely() {
    use super::{CaptureBodyAccess, CaptureOutcome, FilterEvaluator, HeaderValues, ResponseData};
    use crate::storage::{BodySource, BodySourceData};
    let source = include_str!("../../../../skills/proxycrab/evals/fixtures/test-digest.lua");
    let column = ColumnEvaluator::new(source, "digest").unwrap();
    let filter = FilterEvaluator::new(
        "local digest = crypto.hmac('sm3',{key='',data=bytes.view('abc')}); return #digest == 32",
        "digest",
    )
    .unwrap();
    let mut entry = super::tests::entry();
    entry.request.uri = "https://example.com/proxycrab-skill-eval/digest".into();
    entry.response = Some(ResponseData {
        status: 200,
        version: "HTTP/1.1".into(),
        headers: HeaderValues::new(),
    });
    entry.outcome = CaptureOutcome::Success;
    let bodies = CaptureBodyAccess::new(|_| {
        Ok(Some(BodySource {
            data: BodySourceData::Bytes(b"\0\xff\x80abc".to_vec()),
            path: None,
            stored_size: 6,
            content_type: Some("application/octet-stream".into()),
            content_encodings: vec![],
        }))
    });
    for _ in 0..2 {
        assert_eq!(
            column.evaluate_with_bodies(&entry, bodies.clone()).unwrap(),
            "cd9452b895ac632d4183e52597b6307fb8895f1d04390f5ea77d29d5d26d7c3a"
        );
        assert!(
            filter
                .evaluate_with_bodies("", &entry, bodies.clone())
                .unwrap()
        );
    }
    assert_eq!(
        column
            .evaluate_with_bodies(&entry, CaptureBodyAccess::unavailable())
            .unwrap(),
        ""
    );
}

#[test]
fn native_hex_calls_share_the_work_counter_even_without_lua_loops() {
    let (lua, _) = safe_lua().unwrap();
    let encode: mlua::Function = lua.load("return hex.encode").eval().unwrap();
    lua.app_data_ref::<super::InstructionCounter>()
        .unwrap()
        .reset();
    for _ in 0..super::INSTRUCTION_LIMIT {
        assert_eq!(encode.call::<String>("").unwrap(), "");
    }
    assert!(
        encode
            .call::<String>("")
            .unwrap_err()
            .to_string()
            .contains("work limit")
    );
}
