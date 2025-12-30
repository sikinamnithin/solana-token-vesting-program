# Solana Token Vesting Program

An Anchor-based Solana program for creating and managing token vesting schedules with customizable parameters.

## Features

- **Linear Vesting**: Tokens unlock linearly over time after the cliff period
- **Cliff Period**: Configurable waiting period before tokens start unlocking
- **Revocable Vesting**: Optional ability for companies to revoke unvested tokens
- **Secure Escrow**: Tokens are held in program-controlled vault accounts
- **Multiple Schedules**: Create unlimited vesting schedules per beneficiary

## Program Details

- **Program ID** (Devnet): `YX7NekYqBdajibeV4uvToKjsNtgxCPQxJpPX2dJyS9X`
- **Language**: Rust (Anchor Framework)
- **Network**: Solana Devnet

## Prerequisites

- Rust 1.75+
- Solana CLI 1.18+
- Anchor CLI 0.30+
- Node.js 18+ (for testing)

## Installation

```bash
# Install Anchor
cargo install --git https://github.com/coral-xyz/anchor avm --locked --force
avm install latest
avm use latest

# Install dependencies
npm install
```

## Build

```bash
anchor build
```

## Test

```bash
anchor test
```

## Deploy

### Devnet

```bash
anchor deploy --provider.cluster devnet
```

### Mainnet

```bash
# Build with mainnet configuration
anchor build --verifiable

# Deploy
anchor deploy --provider.cluster mainnet
```

## Program Structure

### Instructions

#### 1. `create_vesting`

Creates a new vesting schedule for a beneficiary.

**Parameters:**
- `total_amount`: Total tokens to vest (in smallest unit)
- `start_time`: Unix timestamp when vesting begins
- `cliff_duration`: Seconds before any tokens unlock
- `vesting_duration`: Total vesting period in seconds
- `revocable`: Whether the schedule can be revoked

**Accounts:**
- `vesting_schedule`: PDA to store vesting data
- `vault`: PDA to hold escrowed tokens
- `company`: Signer creating the schedule
- `beneficiary`: Recipient of vested tokens
- `company_token_account`: Source of tokens
- `mint`: Token mint address

#### 2. `claim`

Allows beneficiary to claim unlocked tokens.

**Accounts:**
- `vesting_schedule`: The vesting schedule PDA
- `vault`: Token vault holding escrowed tokens
- `beneficiary`: Signer claiming tokens
- `beneficiary_token_account`: Destination for claimed tokens

#### 3. `revoke`

Allows company to revoke a revocable vesting schedule.

**Accounts:**
- `vesting_schedule`: The schedule to revoke
- `vault`: Token vault
- `company`: Original creator (signer)
- `company_token_account`: Destination for unvested tokens

### Account Structure

```rust
pub struct VestingSchedule {
    pub company: Pubkey,           // Creator of the schedule
    pub beneficiary: Pubkey,        // Recipient
    pub mint: Pubkey,              // Token mint
    pub total_amount: u64,         // Total tokens
    pub claimed_amount: u64,       // Tokens already claimed
    pub start_time: i64,           // Vesting start (Unix timestamp)
    pub cliff_duration: i64,       // Cliff period (seconds)
    pub vesting_duration: i64,     // Total vesting time (seconds)
    pub revocable: bool,           // Can be revoked?
    pub revoked: bool,             // Has been revoked?
    pub bump: u8,                  // PDA bump seed
}
```

## Vesting Formula

```
Before cliff: 0 tokens unlocked
After cliff: unlocked = (time_elapsed / vesting_duration) * total_amount
After full duration: all tokens unlocked
```

## Security Considerations

- All PDAs use proper seed derivation for security
- Vault accounts are owned by the program
- Proper authority checks on all instructions
- Overflow protection on all calculations
- Immutable vesting schedule parameters

## Testing

The program includes comprehensive tests covering:
- Creating vesting schedules
- Claiming tokens (before/after cliff)
- Revoking schedules
- Error cases and edge conditions

Run tests:
```bash
anchor test
```

## Frontend Integration

This program works with the [Solana Token Vesting App](https://github.com/sikinamnithin/solana-token-vesting-app) frontend.

## License

MIT

## Contributing

Contributions are welcome! Please open an issue or PR.

## Audit Status

⚠️ **Not audited** - Use at your own risk. Recommended for educational purposes only.

For production use, please conduct a thorough security audit.
