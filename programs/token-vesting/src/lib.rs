// ============================================================================
// TOKEN VESTING PLATFORM
// ============================================================================
// A complete token vesting system where companies can:
// 1. Create vesting schedules for employees, investors, advisors
// 2. Recipients can claim unlocked tokens over time
// 3. Companies can revoke unvested tokens if needed
//
// Key Features:
// - Linear vesting with cliff period
// - Secure token escrow
// - Revocable/non-revocable schedules
// - Multiple vesting schedules per recipient
// ============================================================================

use anchor_lang::prelude::*;
use anchor_spl::token::{self, Token, TokenAccount, Transfer, Mint};
use anchor_spl::associated_token::AssociatedToken;

declare_id!("YX7NekYqBdajibeV4uvToKjsNtgxCPQxJpPX2dJyS9X");

#[program]
pub mod token_vesting {
    use super::*;

    /// Create a new vesting schedule
    ///
    /// Process:
    /// 1. Transfer tokens from company to escrow vault
    /// 2. Create vesting schedule with timeline
    /// 3. Record beneficiary and vesting parameters
    ///
    /// Params:
    /// - total_amount: Total tokens to vest
    /// - start_time: Unix timestamp when vesting begins
    /// - cliff_duration: Seconds before any tokens unlock (e.g., 31536000 = 1 year)
    /// - vesting_duration: Total vesting period in seconds (e.g., 126144000 = 4 years)
    /// - revocable: Whether company can cancel and reclaim unvested tokens
    pub fn create_vesting(
        ctx: Context<CreateVesting>,
        total_amount: u64,
        start_time: i64,
        cliff_duration: i64,
        vesting_duration: i64,
        revocable: bool,
    ) -> Result<()> {
        let vesting_schedule = &mut ctx.accounts.vesting_schedule;
        let clock = Clock::get()?;

        // Validation
        require!(total_amount > 0, VestingError::InvalidAmount);
        require!(start_time >= clock.unix_timestamp, VestingError::InvalidStartTime);
        require!(cliff_duration >= 0, VestingError::InvalidCliffDuration);
        require!(vesting_duration > 0, VestingError::InvalidVestingDuration);
        require!(
            cliff_duration <= vesting_duration,
            VestingError::CliffExceedsVesting
        );

        // Transfer tokens to escrow vault
        let cpi_accounts = Transfer {
            from: ctx.accounts.company_token_account.to_account_info(),
            to: ctx.accounts.vault.to_account_info(),
            authority: ctx.accounts.company.to_account_info(),
        };
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_ctx = CpiContext::new(cpi_program, cpi_accounts);
        token::transfer(cpi_ctx, total_amount)?;

        // Initialize vesting schedule
        vesting_schedule.company = ctx.accounts.company.key();
        vesting_schedule.beneficiary = ctx.accounts.beneficiary.key();
        vesting_schedule.mint = ctx.accounts.mint.key();
        vesting_schedule.total_amount = total_amount;
        vesting_schedule.claimed_amount = 0;
        vesting_schedule.start_time = start_time;
        vesting_schedule.cliff_duration = cliff_duration;
        vesting_schedule.vesting_duration = vesting_duration;
        vesting_schedule.revocable = revocable;
        vesting_schedule.revoked = false;
        vesting_schedule.bump = ctx.bumps.vesting_schedule;

        msg!("✅ Vesting schedule created!");
        msg!("   Beneficiary: {}", vesting_schedule.beneficiary);
        msg!("   Total amount: {}", total_amount);
        msg!("   Start: {}", start_time);
        msg!("   Cliff: {} seconds", cliff_duration);
        msg!("   Duration: {} seconds", vesting_duration);
        msg!("   Revocable: {}", revocable);

        Ok(())
    }

    /// Claim unlocked tokens
    ///
    /// Process:
    /// 1. Calculate how many tokens are unlocked based on time elapsed
    /// 2. Transfer unlocked tokens to beneficiary
    /// 3. Update claimed amount
    ///
    /// Formula:
    /// - Before cliff: 0 tokens unlocked
    /// - After cliff: linear unlock based on time
    /// - unlocked = (time_elapsed / total_duration) * total_amount
    pub fn claim(ctx: Context<Claim>) -> Result<()> {
        let vesting_schedule = &mut ctx.accounts.vesting_schedule;
        let clock = Clock::get()?;

        // Check if vesting has been revoked
        require!(!vesting_schedule.revoked, VestingError::VestingRevoked);

        // Calculate unlocked amount
        let unlocked_amount = calculate_unlocked_amount(vesting_schedule, clock.unix_timestamp)?;
        let claimable_amount = unlocked_amount
            .checked_sub(vesting_schedule.claimed_amount)
            .ok_or(VestingError::InvalidCalculation)?;

        require!(claimable_amount > 0, VestingError::NoTokensToClaim);

        // Transfer tokens from vault to beneficiary
        let seeds = &[
            b"vesting",
            vesting_schedule.company.as_ref(),
            vesting_schedule.beneficiary.as_ref(),
            vesting_schedule.mint.as_ref(),
            &[vesting_schedule.bump],
        ];
        let signer = &[&seeds[..]];

        let cpi_accounts = Transfer {
            from: ctx.accounts.vault.to_account_info(),
            to: ctx.accounts.beneficiary_token_account.to_account_info(),
            authority: vesting_schedule.to_account_info(),
        };
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_ctx = CpiContext::new_with_signer(cpi_program, cpi_accounts, signer);
        token::transfer(cpi_ctx, claimable_amount)?;

        // Update claimed amount
        vesting_schedule.claimed_amount = vesting_schedule
            .claimed_amount
            .checked_add(claimable_amount)
            .ok_or(VestingError::InvalidCalculation)?;

        msg!("💰 Tokens claimed!");
        msg!("   Amount: {}", claimable_amount);
        msg!("   Total claimed: {}", vesting_schedule.claimed_amount);
        msg!("   Remaining: {}", vesting_schedule.total_amount - vesting_schedule.claimed_amount);

        Ok(())
    }

    /// Revoke vesting and reclaim unvested tokens
    ///
    /// Process:
    /// 1. Verify company authority
    /// 2. Calculate vested amount (beneficiary keeps this)
    /// 3. Return unvested amount to company
    /// 4. Mark schedule as revoked
    ///
    /// Only works if schedule is revocable
    pub fn revoke(ctx: Context<Revoke>) -> Result<()> {
        let vesting_schedule = &mut ctx.accounts.vesting_schedule;
        let clock = Clock::get()?;

        // Validation
        require!(vesting_schedule.revocable, VestingError::NotRevocable);
        require!(!vesting_schedule.revoked, VestingError::AlreadyRevoked);
        require!(
            vesting_schedule.company == ctx.accounts.company.key(),
            VestingError::Unauthorized
        );

        // Calculate unlocked amount (beneficiary keeps this)
        let unlocked_amount = calculate_unlocked_amount(vesting_schedule, clock.unix_timestamp)?;
        let unclaimed_unlocked = unlocked_amount
            .checked_sub(vesting_schedule.claimed_amount)
            .ok_or(VestingError::InvalidCalculation)?;

        // Calculate unvested amount (company reclaims this)
        let unvested_amount = vesting_schedule
            .total_amount
            .checked_sub(unlocked_amount)
            .ok_or(VestingError::InvalidCalculation)?;

        let seeds = &[
            b"vesting",
            vesting_schedule.company.as_ref(),
            vesting_schedule.beneficiary.as_ref(),
            vesting_schedule.mint.as_ref(),
            &[vesting_schedule.bump],
        ];
        let signer = &[&seeds[..]];

        // Transfer unvested tokens back to company
        if unvested_amount > 0 {
            let cpi_accounts = Transfer {
                from: ctx.accounts.vault.to_account_info(),
                to: ctx.accounts.company_token_account.to_account_info(),
                authority: vesting_schedule.to_account_info(),
            };
            let cpi_program = ctx.accounts.token_program.to_account_info();
            let cpi_ctx = CpiContext::new_with_signer(cpi_program, cpi_accounts, signer);
            token::transfer(cpi_ctx, unvested_amount)?;
        }

        // Transfer unclaimed unlocked tokens to beneficiary
        if unclaimed_unlocked > 0 {
            let cpi_accounts = Transfer {
                from: ctx.accounts.vault.to_account_info(),
                to: ctx.accounts.beneficiary_token_account.to_account_info(),
                authority: vesting_schedule.to_account_info(),
            };
            let cpi_program = ctx.accounts.token_program.to_account_info();
            let cpi_ctx = CpiContext::new_with_signer(cpi_program, cpi_accounts, signer);
            token::transfer(cpi_ctx, unclaimed_unlocked)?;

            vesting_schedule.claimed_amount = vesting_schedule
                .claimed_amount
                .checked_add(unclaimed_unlocked)
                .ok_or(VestingError::InvalidCalculation)?;
        }

        // Mark as revoked
        vesting_schedule.revoked = true;

        msg!("🚫 Vesting revoked!");
        msg!("   Unlocked tokens sent to beneficiary: {}", unclaimed_unlocked);
        msg!("   Unvested tokens returned to company: {}", unvested_amount);

        Ok(())
    }
}

// ============================================================================
// HELPER FUNCTIONS
// ============================================================================

/// Calculate how many tokens are unlocked at a given time
fn calculate_unlocked_amount(schedule: &VestingSchedule, current_time: i64) -> Result<u64> {
    // Before vesting starts
    if current_time < schedule.start_time {
        return Ok(0);
    }

    let time_since_start = current_time
        .checked_sub(schedule.start_time)
        .ok_or(VestingError::InvalidCalculation)?;

    // Before cliff
    if time_since_start < schedule.cliff_duration {
        return Ok(0);
    }

    // After full vesting period
    if time_since_start >= schedule.vesting_duration {
        return Ok(schedule.total_amount);
    }

    // During vesting period (linear unlock)
    let unlocked = (schedule.total_amount as u128)
        .checked_mul(time_since_start as u128)
        .ok_or(VestingError::InvalidCalculation)?
        .checked_div(schedule.vesting_duration as u128)
        .ok_or(VestingError::InvalidCalculation)?;

    Ok(unlocked as u64)
}

// ============================================================================
// ACCOUNT VALIDATION STRUCTS
// ============================================================================

#[derive(Accounts)]
pub struct CreateVesting<'info> {
    /// The vesting schedule account (PDA)
    /// Seeds: ["vesting", company, beneficiary, mint]
    #[account(
        init,
        payer = company,
        space = 8 + VestingSchedule::INIT_SPACE,
        seeds = [b"vesting", company.key().as_ref(), beneficiary.key().as_ref(), mint.key().as_ref()],
        bump
    )]
    pub vesting_schedule: Account<'info, VestingSchedule>,

    /// The token mint being vested
    pub mint: Account<'info, Mint>,

    /// Vault to hold the escrowed tokens (PDA owned by vesting_schedule)
    #[account(
        init,
        payer = company,
        associated_token::mint = mint,
        associated_token::authority = vesting_schedule
    )]
    pub vault: Account<'info, TokenAccount>,

    /// Company's token account (source of vested tokens)
    #[account(
        mut,
        constraint = company_token_account.mint == mint.key(),
        constraint = company_token_account.owner == company.key()
    )]
    pub company_token_account: Account<'info, TokenAccount>,

    /// The company creating the vesting schedule
    #[account(mut)]
    pub company: Signer<'info>,

    /// The beneficiary who will receive vested tokens
    /// CHECK: Can be any account
    pub beneficiary: UncheckedAccount<'info>,

    pub system_program: Program<'info, System>,
    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
}

#[derive(Accounts)]
pub struct Claim<'info> {
    /// The vesting schedule
    #[account(
        mut,
        seeds = [b"vesting", vesting_schedule.company.as_ref(), beneficiary.key().as_ref(), vesting_schedule.mint.as_ref()],
        bump = vesting_schedule.bump,
        constraint = vesting_schedule.beneficiary == beneficiary.key() @ VestingError::Unauthorized
    )]
    pub vesting_schedule: Account<'info, VestingSchedule>,

    /// Vault holding the escrowed tokens
    #[account(
        mut,
        associated_token::mint = vesting_schedule.mint,
        associated_token::authority = vesting_schedule
    )]
    pub vault: Account<'info, TokenAccount>,

    /// Beneficiary's token account (destination)
    #[account(
        mut,
        constraint = beneficiary_token_account.mint == vesting_schedule.mint,
        constraint = beneficiary_token_account.owner == beneficiary.key()
    )]
    pub beneficiary_token_account: Account<'info, TokenAccount>,

    /// The beneficiary claiming tokens
    pub beneficiary: Signer<'info>,

    pub token_program: Program<'info, Token>,
}

#[derive(Accounts)]
pub struct Revoke<'info> {
    /// The vesting schedule
    #[account(
        mut,
        seeds = [b"vesting", company.key().as_ref(), vesting_schedule.beneficiary.as_ref(), vesting_schedule.mint.as_ref()],
        bump = vesting_schedule.bump
    )]
    pub vesting_schedule: Account<'info, VestingSchedule>,

    /// Vault holding the escrowed tokens
    #[account(
        mut,
        associated_token::mint = vesting_schedule.mint,
        associated_token::authority = vesting_schedule
    )]
    pub vault: Account<'info, TokenAccount>,

    /// Company's token account (receives unvested tokens)
    #[account(
        mut,
        constraint = company_token_account.mint == vesting_schedule.mint,
        constraint = company_token_account.owner == company.key()
    )]
    pub company_token_account: Account<'info, TokenAccount>,

    /// Beneficiary's token account (receives unlocked tokens)
    #[account(
        mut,
        constraint = beneficiary_token_account.mint == vesting_schedule.mint,
        constraint = beneficiary_token_account.owner == vesting_schedule.beneficiary
    )]
    pub beneficiary_token_account: Account<'info, TokenAccount>,

    /// The company revoking the vesting
    pub company: Signer<'info>,

    pub token_program: Program<'info, Token>,
}

// ============================================================================
// DATA STRUCTURES
// ============================================================================

/// Vesting schedule for a single beneficiary
#[account]
#[derive(InitSpace)]
pub struct VestingSchedule {
    /// The company that created this vesting schedule
    pub company: Pubkey,

    /// The beneficiary who receives vested tokens
    pub beneficiary: Pubkey,

    /// The token mint being vested
    pub mint: Pubkey,

    /// Total amount of tokens in this vesting schedule
    pub total_amount: u64,

    /// Amount already claimed by beneficiary
    pub claimed_amount: u64,

    /// Unix timestamp when vesting begins
    pub start_time: i64,

    /// Duration before any tokens unlock (in seconds)
    pub cliff_duration: i64,

    /// Total vesting duration (in seconds)
    pub vesting_duration: i64,

    /// Whether the vesting can be revoked by company
    pub revocable: bool,

    /// Whether the vesting has been revoked
    pub revoked: bool,

    /// PDA bump seed
    pub bump: u8,
}

// ============================================================================
// ERRORS
// ============================================================================

#[error_code]
pub enum VestingError {
    #[msg("Invalid amount: must be greater than 0")]
    InvalidAmount,

    #[msg("Invalid start time: must be in the future")]
    InvalidStartTime,

    #[msg("Invalid cliff duration: must be non-negative")]
    InvalidCliffDuration,

    #[msg("Invalid vesting duration: must be greater than 0")]
    InvalidVestingDuration,

    #[msg("Cliff duration cannot exceed vesting duration")]
    CliffExceedsVesting,

    #[msg("No tokens available to claim")]
    NoTokensToClaim,

    #[msg("Invalid calculation occurred")]
    InvalidCalculation,

    #[msg("You are not authorized to perform this action")]
    Unauthorized,

    #[msg("Vesting schedule is not revocable")]
    NotRevocable,

    #[msg("Vesting has already been revoked")]
    AlreadyRevoked,

    #[msg("Vesting has been revoked")]
    VestingRevoked,
}

// ============================================================================
// KEY CONCEPTS
// ============================================================================
//
// 1. Linear Vesting Formula:
//    unlocked = (time_elapsed / total_duration) * total_amount
//    Example: 1M tokens over 4 years
//    - After 1 year: 250k unlocked
//    - After 2 years: 500k unlocked
//    - After 4 years: 1M unlocked
//
// 2. Cliff Period:
//    - No tokens unlock before cliff
//    - Common: 1 year cliff, 4 year total vesting
//    - Ensures commitment before any tokens vest
//
// 3. Security Features:
//    - ✅ Tokens held in PDA-controlled escrow
//    - ✅ Only beneficiary can claim
//    - ✅ Only company can revoke (if revocable)
//    - ✅ Checked math prevents overflow
//    - ✅ Time-based calculations use Clock sysvar
//
// 4. Real-World Use Cases:
//    - Employee compensation (4 year vest, 1 year cliff)
//    - Investor allocations (2-3 year vest)
//    - Advisor payments (2 year vest, 6 month cliff)
//    - Community rewards (gradual distribution)
//
