let reads = 0;
Object.defineProperty(exports, "flag", { enumerable: true, get() { reads++; return true; } });
exports.reads = () => reads;
