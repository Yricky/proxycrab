use crate::lua::safe_lua;

fn run(source: &str) {
    let (lua, _) = safe_lua().unwrap();
    lua.load(source).exec().unwrap();
}

#[test]
fn schema_multi_file_round_trip_types_and_unknown_fields() {
    run(r#"
        local inst = protobuf.instance()
        inst:install('request.proto', [[
            package example;
            import 'types/common.proto';
            message Request {
                User user = 1;
                repeated sint32 numbers = 2;
                map<string, User> users = 3;
                oneof choice { string text = 4; uint32 code = 5; }
            }
        ]])
        inst:install('types/common.proto', [[
            syntax = 'proto3'; package example;
            enum Status { UNKNOWN = 0; ACTIVE = 1; }
            message User {
                uint64 id = 1; string name = 2; Status status = 3; bytes data = 4;
                int64 negative = 5; sint64 zigzag = 6; fixed64 fixed = 7;
                sfixed64 signed_fixed = 8; float f = 9; double d = 10; bool ok = 11;
                fixed32 small = 12; sfixed32 signed_small = 13; int32 i = 14;
            }
        ]])
        local schema = inst:compile()
        local user = {id='18446744073709551615', name='Alice', status='ACTIVE', data=bytes.view('\0\1'),
            negative='-9223372036854775808', zigzag='-9223372036854775808', fixed='18446744073709551615',
            signed_fixed='-9223372036854775808', f=1.5, d=-2.5, ok=true, small=4294967295, signed_small=-2147483648, i=-1}
        local encoded = schema:encode('example.Request', {user=user, numbers={-1,0,1}, users={alice=user}, text='hi'})
        user.data[1] = 99
        local value = schema:decode('example.Request', encoded)
        assert(value.user.id == '18446744073709551615' and value.user.name == 'Alice')
        assert(value.user.negative == '-9223372036854775808' and value.user.zigzag == user.zigzag)
        assert(value.user.fixed == user.fixed and value.user.signed_fixed == user.signed_fixed)
        assert(value.user.f == 1.5 and value.user.d == -2.5 and value.user.ok)
        assert(value.user.small == 4294967295 and value.user.signed_small == -2147483648 and value.user.i == -1)
        assert(value.user.data:to_string() == '\0\1' and value.user.status == 'ACTIVE')
        assert(value.numbers[1] == -1 and value.numbers[2] == 0 and value.numbers[3] == 1)
        assert(value.users.alice.name == 'Alice' and value.code == nil and value.text == 'hi')
        value.user.name = 'Bob'
        assert(schema:decode('example.Request', schema:encode('example.Request', value)).user.name == 'Bob')
        local raw = protobuf.decode(encoded)
        local child = protobuf.decode(raw[1].value)
        child[#child+1] = {field=99, wire=0, value='123'}
        raw[1].value = protobuf.encode(child)
        raw[#raw+1] = {field=99, wire=0, value='456'}
        local result = schema:encode('example.Request', schema:decode('example.Request', protobuf.encode(raw)))
        local decoded = protobuf.decode(result)
        assert(protobuf.get(decoded, 99) == nil)
        assert(protobuf.get(protobuf.decode(protobuf.get(decoded,1).value), 99) == nil)
    "#);
}

#[test]
fn schema_defaults_enums_presence_and_required_fields() {
    run(r#"
        local inst = protobuf.instance()
        inst:install('defaults.proto', [[
            syntax='proto2';
            enum State { FIRST=7; SECOND=8; }
            message M {
                required int32 required_value=1;
                optional string text=2 [default='hello'];
                optional State state=3 [default=SECOND];
                optional uint64 id=4 [default=18446744073709551615];
                repeated int32 items=5;
                optional M child=6;
                oneof choice { string a=7; int32 b=8; }
            }
        ]])
        local plain = inst:compile()
        assert(next(plain:decode('M', '')) == nil)
        local defaults = inst:compile({add_default=true})
        local value = defaults:decode('M', '')
        assert(value.required_value == 0 and value.text == 'hello' and value.state == 'SECOND')
        assert(value.id == '18446744073709551615' and #value.items == 0)
        assert(value.child == nil and value.a == nil and value.b == nil)
        assert(not pcall(function() plain:encode('M', {}) end))
        assert(defaults:decode('M', defaults:encode('M', value)).text == 'hello')
        assert(plain:decode('M', string.char(8,0)).required_value == 0)
        inst:install('defaults.proto', [[
            enum State { NONE=0; YES=1; }
            message M { State state=1; optional int32 present=2; map<string,int32> items=3; M child=4; }
        ]])
        local names = inst:compile()
        assert(names:decode('M', string.char(8,99)).state == 99)
        assert(names:decode('M', names:encode('M', {state=99})).state == 99)
        assert(names:decode('M', names:encode('M', {state=1})).state == 'YES')
        assert(names:decode('M', names:encode('M', {state='YES'})).state == 'YES')
        local numbers = inst:compile({enum_type='number', add_default=true})
        assert(numbers:decode('M', numbers:encode('M', {state='YES'})).state == 1)
        local empty = numbers:decode('M', '')
        assert(empty.state == 0 and empty.present == 0 and next(empty.items) == nil and empty.child == nil)
        assert(names:decode('M', names:encode('M', {present=0})).present == 0)
        -- Existing schema snapshots survive replacement.
        assert(defaults:decode('M', '').text == 'hello')
    "#);
}

#[test]
fn schema_imports_diagnostics_and_snapshots() {
    run(r#"
        local inst = protobuf.instance()
        inst:install('a.proto', 'import "b.proto"; message A { B b=1; }')
        local ok, err = pcall(function() return inst:compile() end)
        assert(not ok and tostring(err):find('b.proto',1,true))
        inst:install('b.proto', 'message B { string name=1; }')
        local old = inst:compile()
        assert(old:decode('A', old:encode('A', {b={name='old'}})).b.name == 'old')
        inst:install('b.proto', 'message B { uint32 id=1; }')
        local new = inst:compile()
        assert(new:decode('A', new:encode('A', {b={id=7}})).b.id == 7)
        assert(old:decode('A', old:encode('A', {b={name='old'}})).b.name == 'old')
        inst:install('invalid.proto', 'message Broken {\n string name = ;\n}')
        local ok, err = pcall(function() return inst:compile() end)
        assert(not ok and tostring(err):find('invalid.proto',1,true))
        assert(tostring(err):find(':2:',1,true))
        inst:install('invalid.proto', 'syntax = "proto3";\nmessage Broken {\n string name = ;\n}')
        local ok, err = pcall(function() return inst:compile() end)
        assert(not ok and tostring(err):find('invalid.proto:3:',1,true))
        inst:install('invalid.proto', 'message Fixed {}')
        inst:compile()
        local cycle = protobuf.instance()
        cycle:install('a.proto', 'import "b.proto"; message A{}')
        cycle:install('b.proto', 'import "a.proto"; message B{}')
        assert(not pcall(function() cycle:compile() end))
        local google = protobuf.instance()
        google:install('a.proto', 'import "google/protobuf/any.proto"; message A{}')
        assert(not pcall(function() google:compile() end))
    "#);
}

#[test]
fn schema_rejects_invalid_tables_types_options_and_malformed_messages() {
    run(r#"
        local inst = protobuf.instance()
        inst:install('m.proto', [[
            enum E { ZERO=0; ONE=1; }
            message M { uint32 n=1; int64 large=2; bool ok=3; string text=4; bytes data=5;
                repeated int32 items=6; map<int64,string> labels=7; M child=8;
                oneof choice { int32 a=9; string b=10; } E e=11; }
        ]])
        local schema = inst:compile()
        for _, bad in ipairs({{typo=1}, {n=-1}, {n=4294967296}, {n=1.5}, {large=1}, {ok=1},
            {text=string.char(255)}, {items={[2]=1}}, {items={1,extra=true}}, {a=1,b='x'},
            {labels={[1]='x'}}, {large='9223372036854775808'}, {e='MISSING'}, {e=2147483648}}) do
            assert(not pcall(function() schema:encode('M',bad) end))
        end
        local cycle={}; cycle.child=cycle
        assert(not pcall(function() schema:encode('M',cycle) end))
        assert(not pcall(function() schema:decode('Missing','') end))
        assert(not pcall(function() schema:decode('M', string.char(8)) end))
        assert(not pcall(function() schema:decode('M', string.char(34,1,255)) end))
        assert(not pcall(function() inst:compile({syntax='proto3'}) end))
        assert(not pcall(function() inst:compile({add_default=1}) end))
        assert(not pcall(function() inst:compile({enum_type='invalid'}) end))
        assert(not pcall(function() schema.decode = nil end))
        assert(not pcall(function() rawset(protobuf,'decode',false) end))
        assert(not pcall(function() inst:install('../m.proto','message M{}') end))
        assert(not pcall(function() inst:install('/m.proto','message M{}') end))
    "#);
}

#[test]
fn schema_limits_sources_depth_and_native_work() {
    run(r#"
        local inst = protobuf.instance()
        assert(not pcall(function() inst:install('large.proto', string.rep(' ', 262145)) end))
        inst:install('deep.proto', string.rep('message M {',65)..string.rep('}',65))
        assert(not pcall(function() inst:compile() end))
        local names=protobuf.instance()
        local source='package '..string.rep('p',10000)..';'
        for i=1,100 do source=source..'message M'..i..'{}' end
        names:install('names.proto',source)
        local ok,err=pcall(function() names:compile() end)
        assert(not ok and tostring(err):find('memory',1,true))
        names:install('names.proto','message M{}')
        names:compile()
    "#);
}

#[test]
fn schema_collections_groups_merging_and_ieee_values() {
    run(r#"
        local inst=protobuf.instance()
        inst:install('groups.proto', [[
            syntax='proto2'; message Grouped { optional group Child=1 { optional string text=2; } }
        ]])
        inst:install('m.proto', [[
            // No syntax: proto3, not proto2.
            message M { repeated string texts=1; repeated bytes blobs=2; repeated M children=3;
                map<bool,string> bools=4; map<uint64,string> ids=5; map<int32,int32> ints=6;
                M child=7; string text=8; int32 n=9; float f=10; double d=11; }
        ]])
        local s=inst:compile()
        local value=s:decode('M', s:encode('M', {texts={'a','b'},blobs={'\0',bytes.view('x')},
            children={{text='child'}},bools={[true]='yes',[false]='no'},
            ids={['18446744073709551615']='max'},ints={[-1]=2},f=math.huge,d=0/0}))
        assert(value.texts[2]=='b' and value.blobs[1]:to_string()=='\0' and value.blobs[2]:to_string()=='x')
        assert(value.children[1].text=='child' and value.bools[true]=='yes' and value.bools[false]=='no')
        assert(value.ids['18446744073709551615']=='max' and value.ints[-1]==2)
        assert(value.f==math.huge and value.d~=value.d)
        local grouped=s:decode('Grouped',s:encode('Grouped',{child={text='group'}}))
        assert(grouped.child.text=='group')
        local first=s:encode('M',{child={text='merged'}}):to_string()
        local second=s:encode('M',{child={n=7}}):to_string()
        local merged=s:decode('M',first..second)
        assert(merged.child.text=='merged' and merged.child.n==7)
        assert(not pcall(function() s:encode('M',{f=1e300}) end))
    "#);
}

#[test]
fn schema_limits_packed_elements_messages_memory_and_cache() {
    use crate::lua::bytes::Source;
    let (lua, _) = safe_lua().unwrap();
    lua.load(r#"
        local inst=protobuf.instance()
        inst:install('m.proto','message M { repeated uint32 values=1; M child=2; bytes data=3; }')
        schema=inst:compile()
        local function varint(n)
            local parts={}
            repeat local byte=n & 127; n=n >> 7; parts[#parts+1]=string.char(byte | (n>0 and 128 or 0)) until n==0
            return table.concat(parts)
        end
        local packed=string.rep(string.char(0),10001)
        local ok,err=pcall(function() schema:decode('M',string.char(10)..varint(#packed)..packed) end)
        assert(not ok and tostring(err):find('field count',1,true))
        local nested=''
        for _=1,65 do nested=string.char(18)..varint(#nested)..nested end
        local ok,err=pcall(function() schema:decode('M',nested) end)
        assert(not ok and tostring(err):find('depth',1,true))
    "#).exec().unwrap();
    let file = tempfile::NamedTempFile::new().unwrap();
    file.as_file().set_len(16 * 1024 * 1024 + 1).unwrap();
    lua.globals()
        .set(
            "large",
            Source::file(file.path()).unwrap().view(&lua).unwrap(),
        )
        .unwrap();
    assert!(
        lua.load("schema:decode('M',large)")
            .exec()
            .unwrap_err()
            .to_string()
            .contains("16 MiB")
    );
    let (lua, _) = safe_lua().unwrap();
    lua.load(
        r#"
        for i=1,20 do
            local inst=protobuf.instance()
            inst:install('m.proto','message M'..i..' { string name=1; }')
            local s=inst:compile()
            assert(s:decode('M'..i,s:encode('M'..i,{name='ok'})).name=='ok')
        end
    "#,
    )
    .exec()
    .unwrap();
    lua.gc_collect().unwrap();
    assert!(lua.used_memory() < 1024 * 1024);
}

#[test]
fn schema_native_memory_reservations_fail_without_leaking_budget() {
    use crate::lua::bytes::Source;
    use std::io::Write;
    let (lua, _) = safe_lua().unwrap();
    lua.load(
        r#"
        local inst=protobuf.instance()
        inst:install('m.proto','message M { bytes data=3; }')
        schema=inst:compile()
    "#,
    )
    .exec()
    .unwrap();
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(&[26, 128, 128, 128, 3]).unwrap();
    file.as_file().set_len(5 + 6 * 1024 * 1024).unwrap();
    lua.globals()
        .set(
            "large",
            Source::file(file.path()).unwrap().view(&lua).unwrap(),
        )
        .unwrap();
    lua.load(
        r#"
        local ok,err=pcall(function() schema:decode('M',large) end)
        assert(not ok and tostring(err):find('memory',1,true))
        local ok,err=pcall(function() schema:encode('M',{data=large:sub(6)}) end)
        assert(not ok and tostring(err):find('memory',1,true))
        local small=schema:encode('M',{data='ok'})
        assert(schema:decode('M',small).data:to_string()=='ok')
    "#,
    )
    .exec()
    .unwrap();
}

#[test]
fn schema_extension_payloads_still_obey_preflight_limits() {
    run(r#"
        local inst=protobuf.instance()
        inst:install('m.proto', [[
            syntax='proto2';
            message M { extensions 100 to max; }
            extend M { repeated uint32 values=100 [packed=true]; }
        ]])
        local schema=inst:compile()
        local ok,err=pcall(function()
            schema:decode('M',string.char(162,6,145,78)..string.rep(string.char(0),10001))
        end)
        assert(not ok and tostring(err):find('field count',1,true))
    "#);
}

#[test]
fn schema_public_weak_imports_and_source_instance_limits() {
    run(r#"
        local inst = protobuf.instance()
        inst:install('a.proto', 'import public "b.proto"; message A { B b=1; }')
        inst:install('b.proto', 'message B { string text=1; }')
        inst:install('c.proto', 'import "a.proto"; import weak "empty.proto"; message C { B b=1; }')
        inst:install('empty.proto', 'message Empty{}')
        local schema=inst:compile()
        assert(schema:decode('C',schema:encode('C',{b={text='ok'}})).b.text=='ok')
        local files=protobuf.instance()
        for i=1,64 do files:install('file'..i..'.proto','message M'..i..'{}') end
        files:compile()
        assert(not pcall(function() files:install('extra.proto','message Extra{}') end))
        files:install('file1.proto','message Replaced{}')
        local source=protobuf.instance()
        for i=1,4 do source:install('file'..i..'.proto',string.rep(' ',262144)) end
        assert(not pcall(function() source:install('extra.proto',' ') end))
        source:install('file1.proto','message M{}')
        source:install('extra.proto','message N{}')
        source:compile()
    "#);
}
