import { CaseA } from './a-cleanup-component';
import { CaseB } from './b-cleanup-memo';
import { CaseB2 } from './b2-cleanup-memo-expr';
import { CaseC } from './c-memo-equals';
import { CaseD } from './d-context-boundary';
import { CaseD5 } from './d5-context-removed';
import { CaseE } from './e-signal-escape';
import { CaseF } from './f-props-this';
import { CaseG } from './g-effect-order';
import { CaseH } from './h-show-callback';
import { CaseI } from './i-context-reactive';
import { CaseJ } from './j-signal-export';
import { JWriter } from './j-writer';
import { CaseK } from './k-env-constant';
export function App() {
  return <main><CaseA /><CaseB /><CaseB2 /><CaseC /><CaseD /><CaseD5 /><CaseE /><CaseF /><CaseG /><CaseH /><CaseI /><CaseJ /><JWriter /><CaseK /></main>;
}
