export function Toggle({ on }: { on: boolean }) @{
  <div>
    @if (on) {
      const label = "on";
    }
  </div>
}
