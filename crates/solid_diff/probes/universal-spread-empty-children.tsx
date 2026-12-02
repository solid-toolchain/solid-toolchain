// A spread beside JSX children that render nothing (a line break, `{/* comments */}`): those
// children are none, so the spread's `children` stands, as without them.
export const SpreadNone = (props: any) => <view {...props}></view>;
export const SpreadNewline = (props: any) => (
  <view {...props}>
  </view>
);
export const SpreadComment = (props: any) => <view {...props}>{/* c */}</view>;
export const SpreadText = (props: any) => <view {...props}>text</view>;
