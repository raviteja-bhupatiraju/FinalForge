# $NAME

A native Node.js module written in Rust with napi-rs: `src/lib.rs` is
the module, `__test__/addon.test.mjs` its tests.

    npm install
    npm run build
    npm test

`npm run build` (the napi CLI) compiles the Rust code to
`$ID.<platform>.node` and writes `index.js` and `index.d.ts`, the
TypeScript types.  Then, in JavaScript:

    const { add, Counter } = require('./index.js');
    console.log(add(2, 3));
