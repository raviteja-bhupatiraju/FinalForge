// Loads the addon `zig build` made: a shared library Node loads with
// require() because its name ends in .node.
const path = require('node:path');

module.exports = require(path.join(__dirname, 'zig-out', 'lib', 'node_zig.node'));
