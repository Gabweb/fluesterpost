// The npm types have no IBus. Only what the extension uses.
declare module 'gi://IBus' {
    const IBus: {InputPurpose: {PASSWORD: number, PIN: number}};
    export default IBus;
}
