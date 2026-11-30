import { createSignal, lazy, Loading, Show } from 'solid-js';
const R0 = lazy(() => import('./routes/R0'));
const R1 = lazy(() => import('./routes/R1'));
const R2 = lazy(() => import('./routes/R2'));
const R3 = lazy(() => import('./routes/R3'));
const R4 = lazy(() => import('./routes/R4'));
const R5 = lazy(() => import('./routes/R5'));
const R6 = lazy(() => import('./routes/R6'));
const R7 = lazy(() => import('./routes/R7'));
const R8 = lazy(() => import('./routes/R8'));
const R9 = lazy(() => import('./routes/R9'));
const R10 = lazy(() => import('./routes/R10'));
const R11 = lazy(() => import('./routes/R11'));
const R12 = lazy(() => import('./routes/R12'));
const R13 = lazy(() => import('./routes/R13'));
const R14 = lazy(() => import('./routes/R14'));
const R15 = lazy(() => import('./routes/R15'));
const R16 = lazy(() => import('./routes/R16'));
const R17 = lazy(() => import('./routes/R17'));
const R18 = lazy(() => import('./routes/R18'));
const R19 = lazy(() => import('./routes/R19'));
const R20 = lazy(() => import('./routes/R20'));
const R21 = lazy(() => import('./routes/R21'));
const R22 = lazy(() => import('./routes/R22'));
const R23 = lazy(() => import('./routes/R23'));

const routes = [R0, R1, R2, R3, R4, R5, R6, R7, R8, R9, R10, R11, R12, R13, R14, R15, R16, R17, R18, R19, R20, R21, R22, R23];

export default function App() {
  const [route, setRoute] = createSignal(0);
  const Current = () => {
    const View = routes[route()];
    return <View />;
  };
  return (
    <div class="app">
      <nav>
        <button onClick={() => setRoute(0)}>R0</button>
        <button onClick={() => setRoute(1)}>R1</button>
        <button onClick={() => setRoute(2)}>R2</button>
        <button onClick={() => setRoute(3)}>R3</button>
        <button onClick={() => setRoute(4)}>R4</button>
        <button onClick={() => setRoute(5)}>R5</button>
        <button onClick={() => setRoute(6)}>R6</button>
        <button onClick={() => setRoute(7)}>R7</button>
        <button onClick={() => setRoute(8)}>R8</button>
        <button onClick={() => setRoute(9)}>R9</button>
        <button onClick={() => setRoute(10)}>R10</button>
        <button onClick={() => setRoute(11)}>R11</button>
        <button onClick={() => setRoute(12)}>R12</button>
        <button onClick={() => setRoute(13)}>R13</button>
        <button onClick={() => setRoute(14)}>R14</button>
        <button onClick={() => setRoute(15)}>R15</button>
        <button onClick={() => setRoute(16)}>R16</button>
        <button onClick={() => setRoute(17)}>R17</button>
        <button onClick={() => setRoute(18)}>R18</button>
        <button onClick={() => setRoute(19)}>R19</button>
        <button onClick={() => setRoute(20)}>R20</button>
        <button onClick={() => setRoute(21)}>R21</button>
        <button onClick={() => setRoute(22)}>R22</button>
        <button onClick={() => setRoute(23)}>R23</button>
      </nav>
      <Loading fallback={<p>Loading…</p>}>
        <Show when={route() >= 0}>
          <Current />
        </Show>
      </Loading>
    </div>
  );
}
