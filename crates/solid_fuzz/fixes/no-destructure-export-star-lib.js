let reads = 0;
Object.defineProperty(exports, "x", { enumerable: true, get() { reads++; return 1; } });
exports.starReads = () => reads;
