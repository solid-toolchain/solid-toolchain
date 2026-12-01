import { setCount, setOther } from './j-signal-export';
export function JWriter() { return <button id="J-set" onClick={() => { setCount(2); setOther(6); }}>set J</button>; }
