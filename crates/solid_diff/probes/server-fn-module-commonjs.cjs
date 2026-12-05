"use server";
// #205: a "use server" module that exports through CommonJS is an error: the runtime registers
// ES module exports only. Upstream 2.0.3 registers nothing and empties the client build.
async function save(id) {
  return id;
}
module.exports = { save };
